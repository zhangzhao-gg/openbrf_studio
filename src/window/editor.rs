/*
 * [INPUT]: 当前网格、正在查看的材质定义和用户填写的修改
 * [OUTPUT]: 视口中的临时预览、可审阅的差异和确认后的写入
 * [POS]: 属性栏中的单包编辑
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    model::{Library, Model},
    widgets::{action, choice, entry, field, muted, primary, suggest},
    words::{explain, tr},
};
use crate::{
    Catalog, MAP_NAMES, Source,
    edit::{Change, Plan, Request},
    viewport::Draft,
};
use nsh_base::{SelectItem, theme};
use nsh_core::prelude::*;
use serde_json::Value;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Assign,
    Retexture,
    Transform,
    Revert,
}

/// 正在预览的材质定义。
#[derive(Clone)]
struct Shown {
    name: String,
    /// 通道序号和贴图名。
    maps: Vec<(usize, String)>,
    source: Source,
}

struct Subject {
    id: usize,
    mesh: String,
    material: String,
    shown: Option<Shown>,
    source: Source,
}

fn subject(model: Model, c: &Library) -> Option<Subject> {
    let id = untracked(|| model.selection.with(|s| s.current))?;
    let m = c.meshes.get(id)?;
    let (name, index) = untracked(|| model.draft.with(|d| d.material.clone()))
        .filter(|d| d.0 == id)
        .map_or((m.record.material.clone(), 0), |d| (d.1, d.2));
    let shown = c.candidates(m.source, &name).into_iter().nth(index);
    Some(Subject {
        id,
        mesh: m.record.name.clone(),
        material: m.record.material.clone(),
        shown: shown.map(|s| {
            let slot = |name: &str| MAP_NAMES.iter().position(|n| *n == name);
            let maps = s.maps.iter();
            Shown {
                name: s.name.to_owned(),
                maps: maps
                    .filter_map(|m| Some((slot(m.slot)?, m.name.to_owned())))
                    .collect(),
                source: s.source.clone(),
            }
        }),
        source: c.summary.archives[m.source].clone(),
    })
}

/// 当前单个网格或它的材质位于可写的资源包。
pub fn available(model: Model, c: &Library) -> bool {
    untracked(|| model.selection.with(|s| s.ids.len())) == 1
        && subject(model, c)
            .is_some_and(|s| s.source.editable || s.shown.is_some_and(|m| m.source.editable))
}

fn numbers(fields: [Signal<String>; 3]) -> Option<[f32; 3]> {
    let read = |s: Signal<String>| {
        let value = untracked(|| s.get()).trim().parse::<f32>().ok()?;
        value.is_finite().then_some(value)
    };
    Some([read(fields[0])?, read(fields[1])?, read(fields[2])?])
}

pub fn view(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let Some((c, s)) = model
        .current()
        .and_then(|c| Some((subject(model, &c)?, c)).map(|(s, c)| (c, s)))
    else {
        return row();
    };
    let own = s.source.editable;
    let shared = s.shown.as_ref().filter(|m| m.source.editable).cloned();
    let mut kinds = vec![];
    if own {
        kinds.push((Kind::Assign, tr().editor.assign));
    }
    if shared.is_some() {
        kinds.push((Kind::Retexture, tr().editor.retexture));
    }
    if own {
        kinds.push((Kind::Transform, tr().editor.transform));
    }
    kinds.push((Kind::Revert, tr().editor.revert));
    let mut files: Vec<_> = [
        own.then(|| s.source.file.clone()),
        shared.as_ref().map(|m| m.source.file.clone()),
    ]
    .into_iter()
    .flatten()
    .collect();
    files.dedup();

    let kind = signal(kinds[0].0);
    let slot = signal(0usize);
    let name = signal(String::new());
    let file = signal(files[0].clone());
    let scale = signal("1".to_owned());
    let zero = || signal("0".to_owned());
    let rotate = [zero(), zero(), zero()];
    let offset = [zero(), zero(), zero()];
    let note = signal(tr().editor.untouched.to_owned());
    let busy = signal(false);
    let planned = signal(None::<Arc<(Request, Plan)>>);
    let active = signal(None);
    let before = untracked(|| model.draft.get());
    let names = signal((Arc::new(vec![]), Arc::new(vec![])));
    {
        let (c, id) = (c.clone(), s.id);
        spawn(async move {
            let found = blocking(move || c.edit_options(id)).await;
            if let Ok(Ok(found)) = found {
                let list = |key: &str| -> Vec<String> {
                    let all = found[key].as_array().into_iter().flatten();
                    all.filter_map(Value::as_str).map(str::to_owned).collect()
                };
                let mut textures = vec!["none".to_owned()];
                textures.extend(list("textures"));
                names.set((Arc::new(list("materials")), Arc::new(textures)));
            }
        });
    }
    // 任何改动都让已经核对过的计划失效
    let inputs = computed(move || {
        (
            (kind.get(), slot.get(), name.get(), file.get()),
            scale.get(),
            rotate.map(|s| s.get()),
            offset.map(|s| s.get()),
        )
    });
    let first = stored(true);
    let restore = before.clone();
    effect(move || {
        inputs.with(|_| {});
        if first.replace(false) {
            return;
        }
        untracked(|| {
            if planned.with(Option::is_some) {
                planned.set(None);
                note.set(tr().editor.untouched.into());
                if model.draft.with(|d| *d != restore) {
                    model.try_out(restore.clone());
                }
            }
        });
    });

    let (mesh, shown) = (s.mesh.clone(), shared.clone());
    let archive = s.source.file.clone();
    let request = move || -> Result<Request, &'static str> {
        let to = untracked(|| name.get()).trim().to_owned();
        let named = if to.is_empty() {
            Err(tr().editor.need_name)
        } else {
            Ok(to)
        };
        let archive = archive.clone();
        Ok(match untracked(|| kind.get()) {
            Kind::Assign => Request {
                archive,
                change: Change::Assign {
                    mesh: mesh.clone(),
                    to: named?,
                },
            },
            Kind::Retexture => {
                let Shown {
                    name: material,
                    source,
                    ..
                } = shown.clone().ok_or(tr().editor.locked)?;
                Request {
                    archive: source.file,
                    change: Change::Retexture {
                        material,
                        slot: MAP_NAMES[untracked(|| slot.get())].to_owned(),
                        to: named?,
                    },
                }
            }
            Kind::Transform => {
                let wrong = tr().editor.bad_numbers;
                let scale = untracked(|| scale.get()).trim().parse::<f32>();
                Request {
                    archive,
                    change: Change::Transform {
                        mesh: mesh.clone(),
                        scale: scale
                            .ok()
                            .filter(|v| v.is_finite() && *v > 0.)
                            .ok_or(wrong)?,
                        offset: numbers(offset).ok_or(wrong)?,
                        rotate: numbers(rotate).ok_or(wrong)?,
                    },
                }
            }
            Kind::Revert => Request {
                archive: untracked(|| file.get()),
                change: Change::Revert,
            },
        })
    };
    let id = s.id;
    let library = c.clone();
    let kept = before.clone();
    let preview = move || {
        let request = match request() {
            Ok(request) => request,
            Err(e) => return note.set(e.to_owned()),
        };
        let (c, kept) = (library.clone(), kept.clone());
        busy.set(true);
        note.set(tr().editor.comparing.into());
        let asked = untracked(|| inputs.get());
        spawn(async move {
            let result = blocking(move || {
                let plan = c.edit(&request, None)?;
                Ok::<_, anyhow::Error>((request, plan))
            })
            .await;
            busy.set(false);
            if untracked(|| inputs.get()) != asked {
                return note.set(tr().editor.stale.into());
            }
            let (request, plan) = match result.map_err(anyhow::Error::from).flatten() {
                Ok(done) => done,
                Err(e) => return note.set(explain(&e)),
            };
            let draft = match &request.change {
                Change::Assign { to, .. } => Some(Draft {
                    material: Some((id, to.clone(), 0)),
                    ..Draft::default()
                }),
                Change::Retexture { slot, .. } => Some(Draft {
                    map: Some((id, slot.clone(), plan.difference.after.clone())),
                    ..kept
                }),
                Change::Transform {
                    scale,
                    offset,
                    rotate,
                    ..
                } => Some(Draft {
                    transform: Some((id, *scale, *offset, *rotate)),
                    ..kept
                }),
                Change::Revert => None,
            };
            note.set(
                if draft.is_some() {
                    tr().editor.unsaved
                } else {
                    tr().editor.only_revert
                }
                .into(),
            );
            planned.set(Some(Arc::new((request, plan))));
            if let Some(draft) = draft {
                model.try_out(draft);
            }
        });
    };
    let apply = move || {
        let Some(ready) = untracked(|| planned.get()) else {
            return;
        };
        let c = c.clone();
        busy.set(true);
        note.set(tr().editor.writing.into());
        model.task(async move {
            let result = blocking(move || {
                let (module, game) = c.directories();
                Catalog::open(module, game)?.edit(&ready.0, Some(&ready.1.token))
            })
            .await;
            match result.map_err(anyhow::Error::from).flatten() {
                Ok(plan) => model.reload(
                    (tr().editor.saved)(&plan.archive, &plan.difference.target),
                    |_| {},
                ),
                Err(e) => {
                    busy.set(false);
                    planned.set(None);
                    note.set(explain(&e));
                }
            }
        });
    };
    let cancel = move || {
        let kept = before.clone();
        model.editing.set(false);
        if untracked(|| model.draft.with(|d| *d != kept)) {
            model.try_out(kept);
        }
    };
    let options = stored(kinds);
    let files = stored(files);
    let target = {
        let (own, mesh) = (s.source.file.clone(), s.mesh.clone());
        let shared = shared.clone();
        move || match kind.get() {
            Kind::Revert => tr().editor.revert_from.to_owned(),
            Kind::Retexture => shared
                .as_ref()
                .map_or(String::new(), |m| format!("{}　{}", m.source.file, m.name)),
            _ => format!("{own}　{mesh}"),
        }
    };
    let material = s.material.clone();
    let current = move || {
        let now = match kind.get() {
            Kind::Assign => Some(material.clone()),
            _ => shared.as_ref().and_then(|m| {
                let at = slot.get();
                m.maps
                    .iter()
                    .find(|(i, _)| *i == at)
                    .map(|(_, n)| n.clone())
            }),
        };
        (tr().editor.current)(now.as_deref().unwrap_or(tr().common.none))
    };
    let current = computed(current);
    let naming = move || matches!(kind.get(), Kind::Assign | Kind::Retexture);
    let axes = |label: &'static str, names: [&'static str; 3], fields: [Signal<String>; 3]| {
        let mut line = nsh_core::prelude::view().flex_row().gap(px(4.));
        for (name, value) in names.into_iter().zip(fields) {
            line = line.child(
                nsh_core::prelude::view()
                    .flex_1()
                    .child(entry(name, value, "0")),
            );
        }
        field(label, line)
    };
    row()
        .test_id("editor")
        .gap(px(10.))
        .child(choice(
            tr().editor.kind,
            move || {
                options.with(|o| {
                    o.iter()
                        .enumerate()
                        .map(|(i, (_, title))| SelectItem::new(i.to_string(), *title))
                        .collect()
                })
            },
            move || {
                let now = kind.get();
                options
                    .with(|o| o.iter().position(|k| k.0 == now).unwrap_or(0))
                    .to_string()
            },
            false,
            move |next| {
                let next = next
                    .parse()
                    .ok()
                    .and_then(|i: usize| options.with(|o| o.get(i).copied()));
                if let Some((next, _)) = next {
                    batch(|| {
                        kind.set(next);
                        name.set(String::new());
                    });
                }
            },
        ))
        .child(muted(target))
        .child(when(
            move || kind.get() == Kind::Revert,
            move || {
                choice(
                    tr().editor.revert_package,
                    move || {
                        files
                            .get()
                            .into_iter()
                            .map(|f| SelectItem::new(f.clone(), f))
                            .collect()
                    },
                    move || file.get(),
                    false,
                    move |next| file.set(next.to_owned()),
                )
            },
        ))
        .child(when(
            move || kind.get() == Kind::Retexture,
            move || {
                choice(
                    tr().inspector.channels,
                    || {
                        let slots = tr().common.slots.iter().enumerate();
                        slots
                            .map(|(i, t)| SelectItem::new(i.to_string(), *t))
                            .collect()
                    },
                    move || slot.get().to_string(),
                    false,
                    move |next| slot.set(next.parse().unwrap_or(0)),
                )
            },
        ))
        .child(when(naming, move || {
            nsh_core::prelude::view()
                .gap(px(6.))
                .child(muted(move || current.get()))
                .child(suggest(
                    tr().editor.new_name,
                    name,
                    tr().editor.new_name_hint,
                    move || {
                        names.with(|n| {
                            if kind.get() == Kind::Assign {
                                n.0.clone()
                            } else {
                                n.1.clone()
                            }
                        })
                    },
                    active,
                ))
        }))
        .child(when(
            move || kind.get() == Kind::Transform,
            move || {
                nsh_core::prelude::view()
                    .gap(px(8.))
                    .child(field(
                        tr().editor.scale,
                        entry(tr().editor.scale, scale, "1"),
                    ))
                    .child(axes(tr().editor.rotate, tr().editor.angles, rotate))
                    .child(axes(tr().editor.offset, tr().editor.offsets, offset))
            },
        ))
        .child(dynamic(move || planned.get().map(|p| difference(&p.1))))
        .child(muted(move || note.get()))
        .child(
            row()
                .flex_row()
                .gap(px(8.))
                .child(when(
                    move || planned.with(Option::is_none),
                    move || {
                        primary(
                            || tr().common.preview_changes.to_owned(),
                            move || !busy.get(),
                            preview.clone(),
                        )
                    },
                ))
                .child(when(
                    move || planned.with(Option::is_some),
                    move || {
                        primary(
                            move || {
                                if kind.get() == Kind::Revert {
                                    tr().editor.confirm_revert
                                } else {
                                    tr().editor.write
                                }
                                .to_owned()
                            },
                            move || !busy.get(),
                            apply.clone(),
                        )
                    },
                ))
                .child(action(tr().common.cancel.to_owned(), || false, cancel)),
        )
}

fn difference(plan: &Plan) -> View {
    let d = &plan.difference;
    let label = match MAP_NAMES.iter().position(|n| *n == d.field) {
        Some(i) => tr().common.slots[i],
        None if d.field == "geometry" => tr().editor.extent,
        None => tr().common.material,
    };
    let value = |text: &str| {
        if d.field != "geometry" {
            return if text.is_empty() {
                tr().common.none
            } else {
                text
            }
            .to_owned();
        }
        let Ok(bounds) = serde_json::from_str::<Value>(text) else {
            return text.to_owned();
        };
        let numbers = |key: &str| {
            let all = bounds[key].as_array().into_iter().flatten();
            let all = all.filter_map(Value::as_f64).map(|v| format!("{v:.4}"));
            all.collect::<Vec<_>>().join("  ")
        };
        (tr().editor.extent_value)(&numbers("size"), &numbers("center"))
    };
    let i = &plan.impact;
    nsh_core::prelude::view()
        .test_id("difference")
        .gap(px(6.))
        .p(px(10.))
        .rounded(move || theme().radius)
        .bg(move || theme().background)
        .child(
            text(format!("{} · {label}", d.target))
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(text(value(&d.before)).text_xs())
        .child(muted("↓".to_owned()))
        .child(text(value(&d.after)).text_xs())
        .child(muted((tr().editor.impact)(
            i.meshes.len(),
            i.items.len(),
            i.troops.len(),
        )))
}
