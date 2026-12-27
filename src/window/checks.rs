/*
 * [INPUT]: 资源检查报告、深度检查的进度与取消
 * [OUTPUT]: 按类型分组的问题清单，定位记录时展开详情
 * [POS]: 窗口的完整性检查入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    dialogs::Dialog,
    filter::Page,
    model::{Library, Model},
    widgets::{action, muted, rule},
    words::{explain, say, tr},
};
use crate::resources::{Scan, check_with_scan};
use nsh_base::theme;
use nsh_core::prelude::*;
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, PartialEq, Debug)]
struct Issue {
    text: String,
    place: Option<(Page, usize)>,
}

type Groups = Vec<(&'static str, Vec<Issue>)>;

fn label(kind: &str) -> &'static str {
    match kind {
        "archive" => tr().checks.archive,
        "missing_mesh" => tr().checks.missing_mesh,
        "loadout" => tr().checks.loadout,
        "helmet" => tr().checks.helmet,
        "missing_dds" => tr().checks.missing_dds,
        "missing_frame" => tr().checks.missing_frame,
        "geometry" => tr().checks.geometry,
        "animation" => tr().checks.animation,
        "texture" => tr().checks.texture,
        _ => tr().common.other,
    }
}

fn describe(c: &Library, row: &Value, materials: &HashMap<&str, usize>) -> Issue {
    let word = |key: &str| row[key].as_str().unwrap_or_default();
    let number = |key: &str| row[key].as_u64().unwrap_or_default() as usize;
    let (text, place) = match word("type") {
        "archive" => (format!("{} · {}", word("file"), say(word("error"))), None),
        "missing_mesh" => {
            let id = number("item");
            let role = match word("role") {
                "default" => tr().checks.role_default,
                "carry" => tr().checks.role_carry,
                "projectile" => tr().checks.role_projectile,
                "inventory" => tr().checks.role_inventory,
                role => role,
            };
            let name = &c.roster.items[id].name;
            (
                format!("{name}  #{id} · {role} → {}", word("model")),
                Some((Page::Item, id)),
            )
        }
        "helmet" => {
            let id = number("item");
            let name = &c.roster.items[id].name;
            let mut text = format!("{name}  #{id} · {}", say(word("error")));
            if let Some(fix) = row["fix"].as_object() {
                let list = |key: &str| {
                    let values = fix[key].as_array().into_iter().flatten();
                    values.map(Value::to_string).collect::<Vec<_>>().join(", ")
                };
                text += &(tr().checks.fix)(&list("rotate"), &list("offset"));
            }
            (text, Some((Page::Item, id)))
        }
        "loadout" => {
            let id = number("troop");
            let notes: Vec<_> = row["warnings"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(say)
                .collect();
            let name = &c.roster.troops[id].name;
            (
                format!("{name}  #{id} · {}", notes.join(tr().checks.comma)),
                Some((Page::Troop, id)),
            )
        }
        "missing_frame" => (
            format!("{}_{}.dds", word("name"), number("frame")),
            Some((Page::Texture, number("index"))),
        ),
        "missing_dds" => (
            format!("{} → {}", word("material"), word("name")),
            materials
                .get(word("material"))
                .map(|&id| (Page::Material, id)),
        ),
        "geometry" => {
            let id = number("mesh");
            (
                format!("{} · {}", c.meshes[id].record.name, say(word("error"))),
                Some((Page::Mesh, id)),
            )
        }
        "texture" => (
            format!("{} · {}", word("file"), say(word("error"))),
            Some((Page::Texture, number("index"))),
        ),
        "animation" => (
            format!(
                "{} · {}",
                c.animations[number("index")].record.name,
                say(word("error"))
            ),
            None,
        ),
        _ => (row.to_string(), None),
    };
    Issue { text, place }
}

fn arrange(c: &Library, report: &Value) -> Groups {
    let mut groups: Groups = vec![];
    let mut push =
        |name: &'static str, issue: Issue| match groups.iter_mut().find(|(n, _)| *n == name) {
            Some((_, list)) => list.push(issue),
            None => groups.push((name, vec![issue])),
        };
    let mut materials = HashMap::new();
    for (id, m) in c.materials().enumerate() {
        materials.entry(m.record.name.as_str()).or_insert(id);
    }
    let list = |key: &str| report[key].as_array().into_iter().flatten();
    for row in list("issues") {
        let name = label(row["type"].as_str().unwrap_or_default());
        push(name, describe(c, row, &materials));
    }
    for note in list("missing_packages").chain(list("warnings")) {
        let text = note.as_str().map_or_else(|| note.to_string(), say);
        push(tr().checks.loading, Issue { text, place: None });
    }
    let ids = |key: &str| {
        list(key)
            .filter_map(Value::as_u64)
            .map(|i| i as usize)
            .collect::<Vec<_>>()
    };
    for id in ids("unmatched_texture_ids") {
        let text = c.images[id].name.clone();
        let place = Some((Page::Texture, id));
        push(tr().checks.undefined_dds, Issue { text, place });
    }
    for id in ids("unresolved_mesh_ids") {
        let m = &c.meshes[id].record;
        let text = format!("{} → {}", m.name, m.material);
        let place = Some((Page::Mesh, id));
        push(tr().checks.unresolved, Issue { text, place });
    }
    for id in ids("empty_mesh_ids") {
        let text = c.meshes[id].record.name.clone();
        let place = Some((Page::Mesh, id));
        push(tr().checks.empty, Issue { text, place });
    }
    groups
}

pub fn open(model: Model) {
    model.dialog.set(Some(Dialog::Checks));
}

#[derive(Clone, PartialEq, Default)]
struct Progress {
    running: bool,
    done: u64,
    total: u64,
}

#[derive(Clone, PartialEq)]
enum Line {
    Group(&'static str, usize, bool),
    Issue(Issue),
}

pub fn view(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let Some(c) = model.current() else {
        return row();
    };
    let groups = signal(None::<Arc<Groups>>);
    let opened = signal(Vec::<&'static str>::new());
    let progress = signal(Progress::default());
    let note = signal(tr().checks.running.to_owned());
    // 清理时信号已经释放，正在进行的检查要放在信号之外
    let active = Arc::new(Mutex::new(None::<Arc<Scan>>));
    let run = {
        let (c, active) = (c.clone(), active.clone());
        move |deep: bool| {
            let scan = deep.then(|| Arc::new(Scan::default()));
            *active.lock().unwrap() = scan.clone();
            progress.set(Progress {
                running: deep,
                ..Progress::default()
            });
            let library = c.clone();
            spawn(async move {
                let start = std::time::Instant::now();
                let watched = scan.clone();
                let ticker = watched.map(|scan| {
                    set_interval(Duration::from_millis(120), move || {
                        let now = scan.progress();
                        progress.update(|p| {
                            p.done = now["done"].as_u64().unwrap_or_default();
                            p.total = now["total"].as_u64().unwrap_or_default();
                        });
                    })
                });
                let shown = library.clone();
                let result = blocking(move || {
                    let report = check_with_scan(&library, scan.as_deref())?;
                    Ok::<_, anyhow::Error>(arrange(&library, &report))
                })
                .await;
                if let Some(ticker) = ticker {
                    ticker.cancel();
                }
                progress.set(Progress::default());
                note.set(match result.map_err(anyhow::Error::from).flatten() {
                    Ok(found) => {
                        let summary = &shown.summary;
                        let count: usize = found.iter().map(|g| g.1.len()).sum();
                        groups.set(Some(Arc::new(found)));
                        let time = if deep {
                            (tr().checks.took)(&start.elapsed().as_millis().to_string())
                        } else {
                            tr().checks.shallow.to_owned()
                        };
                        (tr().checks.summary)(
                            summary.mesh_count,
                            summary.dds_count,
                            shown.animations.len(),
                            count,
                            &time,
                        )
                    }
                    Err(e) => explain(&e),
                });
            });
        }
    };
    run(false);
    let stop = move || {
        if let Some(scan) = active.lock().unwrap().as_ref() {
            scan.cancel();
        }
    };
    // 关闭对话框时停止检查
    cleanup(stop.clone());
    let lines = computed(move || {
        let mut lines = vec![];
        for (name, issues) in groups.get().iter().flat_map(|g| g.iter()) {
            let open = opened.with(|o| o.contains(name));
            lines.push(Line::Group(name, issues.len(), open));
            if open {
                lines.extend(issues.iter().cloned().map(Line::Issue));
            }
        }
        lines
    });
    let busy = move || progress.with(|p| p.running);
    row()
        .flex_shrink(1.)
        .child(
            row()
                .gap(px(4.))
                .px(px(18.))
                .py(px(10.))
                .child(muted(move || note.get()))
                .child(muted(tr().checks.hint.to_owned())),
        )
        .child(rule())
        .child(
            list(
                move || lines.with(Vec::len),
                move |at| {
                    line(model, opened, move || {
                        lines.with(|l| l.get(at.index()).cloned())
                    })
                },
            )
            .estimated_item_size(px(30.))
            .label(tr().checks.result)
            .h(px(420.)),
        )
        .child(rule())
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .px(px(14.))
                .py(px(10.))
                .child(action(
                    move || {
                        if busy() {
                            tr().checks.stop
                        } else {
                            tr().checks.deep
                        }
                        .to_owned()
                    },
                    || true,
                    move || {
                        if untracked(busy) {
                            stop();
                        } else {
                            run(true);
                        }
                    },
                ))
                .child(when(busy, move || {
                    muted(move || {
                        progress.with(|p| match p.total {
                            0 => tr().checks.starting.to_owned(),
                            total => (tr().checks.progress)(p.done, total),
                        })
                    })
                    .tabular_nums()
                })),
        )
}

fn line(
    model: Model,
    opened: Signal<Vec<&'static str>>,
    line: impl Fn() -> Option<Line> + Copy + 'static,
) -> View {
    let title = move || match line() {
        Some(Line::Group(name, count, open)) => {
            format!("{}　{name} · {count}", if open { "▾" } else { "▸" })
        }
        Some(Line::Issue(issue)) => issue.text + if issue.place.is_some() { "  ↗" } else { "" },
        None => String::new(),
    };
    let group = move || matches!(line(), Some(Line::Group(..)));
    nsh_core::prelude::view()
        .min_h(px(30.))
        .py(px(5.))
        .justify_center()
        .pl(move || px(if group() { 18. } else { 40. }))
        .pr(px(18.))
        .hover(|s| s.bg(move || theme().secondary))
        .on_press(move || match untracked(line) {
            Some(Line::Group(name, ..)) => {
                opened.update(|o| match o.iter().position(|n| *n == name) {
                    Some(i) => drop(o.remove(i)),
                    None => o.push(name),
                })
            }
            Some(Line::Issue(Issue {
                place: Some((page, id)),
                ..
            })) => {
                model.dialog.set(None);
                model.focus_mode.set(false);
                model.details.set(true);
                model.go(page, Some(id));
            }
            _ => {}
        })
        .child(text(title).text_sm().number_of_lines(4))
}
