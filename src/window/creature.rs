/*
 * [INPUT]: GLB、glTF、FBX 或 SMD 文件，和上次导入时保存的设置
 * [OUTPUT]: 随选项更新的检查结果、动画与动作的对照表、确认后的写入
 * [POS]: 导入带骨骼的模型，重新导入时也供时间轴和受击范围写入修改
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    dialogs::Dialog,
    filter::Page,
    model::{Library, Model},
    transfer::{self, Steps},
    widgets::{action, choice, field, hint, muted, number, rule, segments, text_entry},
    words::{explain, say, tr},
};
use crate::{
    import::{Report, Track},
    transfer::{Act, Creature, Import, Op, Plan, Request, transfer as plan},
};
use nsh_base::{SelectItem, theme};
use nsh_core::{file_dialog::FileFilter, prelude::*, storage::Storage};
use std::{
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub const KINDS: [&str; 4] = ["glb", "gltf", "fbx", "smd"];
/// 坐骑在 `item_kinds1.txt` 里的类型编号。
const HORSE: u8 = 1;

/// 选定的文件，和要替换的已导入模型。
#[derive(Clone, PartialEq)]
pub struct Draft {
    file: PathBuf,
    replace: Option<String>,
}

/// 动作在动作表里的名称，没有写前缀的补上模型名。
pub fn full_name(creature: &str, action: &str) -> String {
    if action.starts_with(creature) {
        action.to_owned()
    } else {
        format!("{creature}_{action}")
    }
}

/// 由文件名得到的资源名前缀。
fn slug(file: &Path) -> String {
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let mut out = String::new();
    for c in stem.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_end_matches('_');
    if out.is_empty() { "model" } else { out }.to_owned()
}

/// 来源文件的完整路径只记在本机，不写进 MOD。
fn place(c: &Library, name: &str) -> String {
    format!("creature:{}:{name}", c.directories().0.display())
}

fn picker(title: String) -> impl Future<Output = Option<PathBuf>> {
    let answer = file_dialog()
        .title(title)
        .filter(FileFilter::new(tr().creature.kinds, KINDS))
        .open_file();
    async move { answer.await.ok().flatten() }
}

/// 上次导入用的文件，不在原处时请用户选择。
async fn source(c: &Library, creature: &str, file: &str) -> Option<PathBuf> {
    let known = Storage::get_item(&place(c, creature)).map(PathBuf::from);
    match known.filter(|p| p.is_file()) {
        Some(path) => Some(path),
        None => picker((tr().creature.pick_again)(file)).await,
    }
}

/// 沿用上次设置的重新导入，还没有指定文件。
fn again(c: &Library, creature: &Creature) -> Request {
    let skeleton = creature.skeleton();
    let mut rigs = c.skeletons.iter();
    let rig = rigs.find(|s| s.record.name.eq_ignore_ascii_case(&skeleton));
    let archive = rig.map(|s| c.summary.archives[s.source].file.clone());
    // 当时用了已有的材质，记录里就没有材质
    let mesh = creature.records.get("mesh").and_then(|m| m.first());
    let material = mesh.filter(|_| !creature.records.contains_key("material"));
    let material = material.and_then(|name| {
        let found = c.meshes.iter().find(|m| m.record.name == *name)?;
        Some(found.record.material.clone())
    });
    let mut settings = creature.settings.clone();
    settings.replace = true;
    Request {
        create: archive.is_none(),
        archive: archive.unwrap_or_else(|| format!("{}.brf", creature.name)),
        name: Some(creature.name.clone()),
        material,
        import: Some(settings),
        ..Request::new(Op::Model)
    }
}

/// 每段动画各成一个动作时，计划里写下的动作。
fn spelled(plan: &Plan, report: &Report) -> Vec<Act> {
    let word = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let rows = plan.mapping.iter().filter(|m| m["kind"] == "animation");
    // 骑手的动画也在里面，它们的来源不是文件里的动画
    rows.filter(|m| report.clips.iter().any(|c| m["from"] == c.name))
        .map(|m| Act {
            name: word(&m["to"]),
            clip: word(&m["from"]),
            ..Act::default()
        })
        .collect()
}

fn report(plan: &Plan) -> Report {
    let read = |v: &serde_json::Value| serde_json::from_value(v.clone()).ok();
    plan.report.as_ref().and_then(read).unwrap_or_default()
}

/// 修改一个已导入模型的设置，核对后重新导入。
pub fn revise(model: Model, name: &str, change: impl FnOnce(&mut Import) + 'static) {
    let Some(c) = model.current() else { return };
    let Some(creature) = c.creatures().iter().find(|x| x.name == name) else {
        return;
    };
    let mut request = again(&c, creature);
    let (name, file) = (name.to_owned(), creature.source.clone());
    model.task(async move {
        let Some(file) = source(&c, &name, &file).await else {
            return model.status.set(tr().creature.needs_file.into());
        };
        request.file = Some(file);
        model.status.set(tr().creature.checking.into());
        let (library, base) = (c.clone(), request.clone());
        let known = base.import.as_ref().and_then(|i| i.actions.clone());
        let acts = blocking(move || match known {
            Some(acts) => Ok(acts),
            None => plan(&library, &base, None).map(|p| spelled(&p, &report(&p))),
        });
        model.status.set(String::new());
        match acts.await.map_err(anyhow::Error::from).flatten() {
            Ok(acts) => {
                let settings = request.import.get_or_insert_default();
                settings.actions = Some(acts);
                change(settings);
                transfer::open(model, request, None);
            }
            Err(e) => model
                .dialog
                .set(Some(Dialog::notice(tr().transfer.model, explain(&e)))),
        }
    });
}

/// 选择文件后打开导入对话框。
pub fn pick(model: Model) {
    let answer = picker(tr().creature.pick.to_owned());
    model.task(async move {
        if let Some(file) = answer.await {
            open(model, file);
        }
    });
}

/// 文件名与上次导入的相同时，默认替换那一个。
pub fn open(model: Model, file: PathBuf) {
    let Some(c) = model.current() else { return };
    let label = file.file_name().unwrap_or_default().to_string_lossy();
    let mut known = c.creatures().iter();
    let replace = known.find(|x| x.source == label).map(|x| x.name.clone());
    let draft = Draft { file, replace };
    model.dialog.set(Some(Dialog::Creature(draft)));
}

/// 当前网格所属的已导入模型。
pub fn current(model: Model, c: &Library) -> Option<usize> {
    let id = untracked(|| {
        let mesh = model.page.get() == Page::Mesh;
        model.selection.with(|s| s.current).filter(|_| mesh)
    })?;
    let name = &c.meshes.get(id)?.record.name;
    c.creatures().iter().position(|x| {
        let mut own = x.records.get("mesh").into_iter().flatten();
        own.any(|m| m == name)
    })
}

/// 重新导入当前网格所属的模型。
pub fn reopen(model: Model) {
    let Some(c) = model.current() else { return };
    let Some(at) = current(model, &c) else { return };
    model.task(async move {
        let creature = &c.creatures()[at];
        let Some(file) = source(&c, &creature.name, &creature.source).await else {
            return;
        };
        let replace = Some(creature.name.clone());
        model
            .dialog
            .set(Some(Dialog::Creature(Draft { file, replace })));
    });
}

#[derive(Clone, Copy, PartialEq)]
enum Sizing {
    Keep,
    Height,
    Scale,
}

/// 对照表的一行：文件里的一段动画和它成为的动作。
#[derive(Clone, PartialEq)]
struct Line {
    on: bool,
    act: Act,
    frames: usize,
    seconds: f64,
    looped: bool,
    error: f64,
}

impl Line {
    fn measure(&mut self, track: &Track) {
        (self.frames, self.seconds) = (track.frames, track.seconds);
        (self.looped, self.error) = (track.looped, track.error_cm);
    }
}

/// 最近一次检查的结果。
#[derive(PartialEq)]
struct Checked {
    report: Report,
    warnings: Vec<String>,
}

#[derive(Clone, Copy)]
struct State {
    file: Stored<PathBuf>,
    /// 要替换的模型，空表示新的模型。
    target: Signal<String>,
    name: Signal<String>,
    archive: Signal<String>,
    sizing: Signal<Sizing>,
    amount: Signal<Option<f64>>,
    turn: Signal<f64>,
    fps: Signal<f64>,
    in_place: Signal<bool>,
    reduce: Signal<bool>,
    race: Signal<bool>,
    mount: Signal<String>,
    seat: Signal<Option<f64>>,
    lines: Signal<Vec<Line>>,
    /// 界面上没有的设置，例如受击范围和动作用途。
    base: Signal<Import>,
    checked: Signal<Option<Arc<Checked>>>,
    steps: Steps,
}

impl State {
    fn new(c: &Library, draft: &Draft, busy: Signal<bool>) -> Self {
        let state = Self {
            file: stored(draft.file.clone()),
            target: signal(String::new()),
            name: signal(slug(&draft.file)),
            archive: signal(String::new()),
            sizing: signal(Sizing::Keep),
            amount: signal(None),
            turn: signal(0.),
            fps: signal(30.),
            in_place: signal(false),
            reduce: signal(false),
            race: signal(false),
            mount: signal(String::new()),
            seat: signal(None),
            lines: signal(vec![]),
            base: signal(Import::default()),
            checked: signal(None),
            steps: Steps::new(busy),
        };
        if let Some(name) = &draft.replace {
            state.aim(c, name);
        }
        state
    }

    /// 换成新的模型，或载入一个已导入模型的设置。
    fn aim(self, c: &Library, name: &str) {
        let creature = c.creatures().iter().find(|x| x.name == name);
        let settings = creature.map_or_else(Import::default, |x| x.settings.clone());
        let options = settings.options.clone();
        batch(|| {
            self.target.set(name.to_owned());
            match creature {
                Some(creature) => self.name.set(creature.name.clone()),
                None => self.name.set(slug(&self.file.get())),
            }
            self.sizing.set(match (options.height, options.scale) {
                (Some(_), _) => Sizing::Height,
                (None, Some(_)) => Sizing::Scale,
                _ => Sizing::Keep,
            });
            self.amount.set(options.height.or(options.scale));
            self.turn.set(options.turn);
            self.fps.set(options.fps);
            self.in_place.set(options.in_place);
            self.reduce.set(options.reduce);
            self.race.set(settings.race);
            self.mount.set(settings.mount.clone().unwrap_or_default());
            self.seat.set(settings.seat.map(f64::from));
            let acts = settings.actions.iter().flatten();
            let line = |act: &Act| Line {
                on: true,
                act: act.clone(),
                frames: 0,
                seconds: 0.,
                looped: false,
                error: 0.,
            };
            self.lines.set(acts.map(line).collect());
            self.base.set(settings);
        });
    }

    fn request(self, c: &Library) -> Request {
        let target = self.target.get();
        let creature = c.creatures().iter().find(|x| x.name == target);
        let name = self.name.get().trim().to_owned();
        let mut settings = self.base.get();
        let lines = self.lines.get();
        let options = &mut settings.options;
        let amount = self.amount.get();
        options.height = amount.filter(|_| self.sizing.get() == Sizing::Height);
        options.scale = amount.filter(|_| self.sizing.get() == Sizing::Scale);
        (options.turn, options.fps) = (self.turn.get(), self.fps.get());
        (options.in_place, options.reduce) = (self.in_place.get(), self.reduce.get());
        let off = lines.iter().any(|l| !l.on);
        let kept = lines.iter().filter(|l| l.on);
        options.clips = kept
            .clone()
            .filter(|_| off)
            .map(|l| l.act.clip.clone())
            .collect();
        options.clips.sort_unstable();
        options.clips.dedup();
        settings.race = self.race.get();
        settings.mount = Some(self.mount.get()).filter(|m| !m.is_empty());
        settings.seat = self.seat.get().map(|v| v as f32);
        if !lines.is_empty() {
            let acts: Vec<Act> = kept.map(|l| l.act.clone()).collect();
            let known = |a: &String| acts.iter().any(|act| full_name(&name, &act.name) == *a);
            settings.uses.retain(|_, action| known(action));
            settings.actions = Some(acts);
        }
        settings.replace = creature.is_some();
        let base = match creature {
            Some(creature) => again(c, creature),
            None => {
                let archive = self.archive.get();
                Request {
                    create: archive.is_empty(),
                    archive: if archive.is_empty() {
                        format!("{name}.brf")
                    } else {
                        archive
                    },
                    name: Some(name),
                    ..Request::new(Op::Model)
                }
            }
        };
        Request {
            file: Some(self.file.get()),
            import: Some(settings),
            ..base
        }
    }

    /// 用检查结果补全对照表。文件里多出来的动画在重新导入时默认不勾选。
    fn fill(self, report: &Report, spelled: &[Act]) {
        let fresh = untracked(|| self.lines.with(Vec::is_empty));
        self.lines.update(|lines| {
            for (track, act) in report.clips.iter().zip(spelled) {
                let mut found = false;
                for line in lines.iter_mut().filter(|l| l.act.clip == track.name) {
                    line.measure(track);
                    found = true;
                }
                if !found {
                    let mut line = Line {
                        on: fresh,
                        act: act.clone(),
                        frames: 0,
                        seconds: 0.,
                        looped: false,
                        error: 0.,
                    };
                    line.measure(track);
                    lines.push(line);
                }
            }
        });
    }
}

/// 选项停止变化后重新检查，只有最后一次的结果会显示。
fn watch(state: State, c: Library) {
    let request = {
        let c = c.clone();
        computed(move || state.request(&c))
    };
    effect(move || {
        let request = request.get();
        let c = c.clone();
        let work = spawn(async move {
            state.steps.note.set(tr().creature.checking.into());
            timer(Duration::from_millis(350)).await;
            let result = blocking(move || {
                let plan = plan(&c, &request, None)?;
                let report = report(&plan);
                let acts = spelled(&plan, &report);
                Ok::<_, anyhow::Error>((report, acts, plan.warnings))
            });
            match result.await.map_err(anyhow::Error::from).flatten() {
                Ok((report, acts, warnings)) => batch(|| {
                    state.steps.note.set(String::new());
                    // 导入的提示由下面的摘要和变更预览分别列出
                    state.fill(&report, &acts);
                    let warnings = warnings.iter().map(|w| say(w)).collect();
                    state
                        .checked
                        .set(Some(Arc::new(Checked { report, warnings })));
                }),
                Err(e) => {
                    state.checked.set(None);
                    state.steps.note.set(explain(&e));
                }
            }
        });
        cleanup(move || work.cancel());
    });
}

pub fn view(model: Model, draft: &Draft, busy: Signal<bool>) -> View {
    let Some(c) = model.current() else {
        return nsh_core::prelude::view();
    };
    let state = State::new(&c, draft, busy);
    watch(state, c.clone());
    let shown = c.clone();
    let build = {
        let c = c.clone();
        move || Ok(untracked(|| state.request(&c)))
    };
    let ready = move || state.checked.with(Option::is_some);
    transfer::shell(
        model,
        state.steps,
        c,
        move || form(state, &shown),
        build,
        ready,
        move |c, request, _| {
            let name = request.name.clone().unwrap_or_default();
            if let Some(file) = &request.file
                && let Err(e) = Storage::set_item(place(c, &name), file.display().to_string())
            {
                log::warn!("source path not saved: {e}");
            }
            reveal(model, c, &name);
        },
    )
}

/// 导入后显示整个模型，播放它的第一个动作。
fn reveal(model: Model, c: &Library, name: &str) {
    let creature = c.creatures().iter().find(|x| x.name == name);
    let Some(creature) = creature else { return };
    let mut meshes = creature.records.get("mesh").into_iter().flatten();
    let own = |m: &&String| m.split('.').next() == Some(name);
    let Some(first) = meshes.find(own) else {
        return;
    };
    let Some(id) = c.meshes.iter().position(|m| m.record.name == *first) else {
        return;
    };
    let action = creature.actions.first().cloned();
    batch(|| {
        model.go(Page::Mesh, Some(id));
        model.group();
        model.rigged.set(true);
        model.timeline.set(action.is_some());
        model.details.set(true);
    });
    // 从斜侧看得清四肢，新场景装配好后按这个角度取景
    model.frame(-45.);
    model.act(action.unwrap_or_else(|| "bind".to_owned()), None);
}

fn form(state: State, c: &Library) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    let file = state.file.get();
    let mut fields = row()
        .gap(px(9.))
        .child(muted(file.display().to_string()).number_of_lines(1));
    if !c.creatures().is_empty() {
        let names = c.creatures().iter().map(|x| x.name.clone());
        let names = stored(names.collect::<Vec<_>>());
        let library = c.clone();
        fields = fields.child(field(
            words.target,
            choice(
                words.target,
                move || {
                    let known = names.get().into_iter();
                    let known = known.map(|n| SelectItem::new(n.clone(), (words.replace)(&n)));
                    std::iter::once(SelectItem::new("new", words.fresh))
                        .chain(known)
                        .collect()
                },
                move || {
                    Some(state.target.get())
                        .filter(|t| !t.is_empty())
                        .unwrap_or("new".into())
                },
                false,
                move |next| {
                    state.checked.set(None);
                    state.aim(&library, if next == "new" { "" } else { next });
                },
            ),
        ));
    }
    let archives = c.summary.archives.iter().filter(|a| a.editable);
    let archives = stored(archives.map(|a| a.file.clone()).collect::<Vec<_>>());
    fields = fields.child(dynamic(move || {
        if !state.target.with(String::is_empty) {
            return Some(muted(words.replace_hint).into_element());
        }
        let name = text_entry(tr().common.name, words.name_hint)
            .value(state.name)
            .on_change(move |next: &str| state.name.set(next.to_owned()));
        let pack = choice(
            tr().transfer.target,
            move || {
                let fresh = (words.new_archive)(state.name.get().trim());
                let known = archives.get().into_iter();
                std::iter::once(SelectItem::new("new", fresh))
                    .chain(known.map(|n| SelectItem::new(n.clone(), n)))
                    .collect()
            },
            move || {
                Some(state.archive.get())
                    .filter(|t| !t.is_empty())
                    .unwrap_or("new".into())
            },
            true,
            move |next| {
                let next = if next == "new" { "" } else { next };
                state.archive.set(next.to_owned());
            },
        );
        let pair = row()
            .gap(px(9.))
            .child(field(tr().common.name, name.tooltip(hint(words.name_hint))))
            .child(field(tr().transfer.target, pack));
        Some(pair.into_element())
    }));
    fields
        .child(options(state, c))
        .child(rule())
        .child(dynamic(move || state.checked.get().map(|c| summary(&c))))
        .child(clips(state))
}

fn options(state: State, c: &Library) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    let size = row()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(
            segments(
                &[
                    (Sizing::Keep, words.size_keep),
                    (Sizing::Height, words.size_height),
                    (Sizing::Scale, words.size_scale),
                ],
                move || state.sizing.get(),
                move |next| {
                    batch(|| {
                        state.sizing.set(next);
                        state.amount.set(None);
                    });
                },
            )
            .w(px(230.)),
        )
        .child(dynamic(move || {
            let label = match state.sizing.get() {
                Sizing::Keep => return None,
                Sizing::Height => words.height,
                Sizing::Scale => words.scale,
            };
            let set = move |v: Option<f64>| state.amount.set(v.filter(|v| *v > 0.));
            let input = number(label, "", 3, move || state.amount.get(), set);
            Some(
                row()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(row().w(px(80.)).child(input))
                    .child(muted(label)),
            )
        }));
    let turn = number(
        words.turn,
        "0",
        1,
        move || Some(state.turn.get()),
        move |v| state.turn.set(v.unwrap_or(0.)),
    );
    let fps = number(
        words.fps,
        "30",
        1,
        move || Some(state.fps.get()),
        move |v| state.fps.set(v.filter(|v| *v >= 1.).unwrap_or(30.)),
    );
    let toggle = |label: &'static str, about: &'static str, on: Signal<bool>| {
        action(label, move || on.get(), move || on.update(|v| *v = !*v)).tooltip(hint(about))
    };
    let mut body = row()
        .gap(px(9.))
        .child(field(words.size, size))
        .child(
            row()
                .flex_row()
                .gap(px(16.))
                .child(
                    row()
                        .flex_1()
                        .child(field(words.turn, turn).tooltip(hint(words.turn_hint))),
                )
                .child(row().flex_1().child(field(words.fps, fps))),
        )
        .child(
            row()
                .flex_row()
                .flex_wrap()
                .gap(px(6.))
                .child(toggle(words.in_place, words.in_place_hint, state.in_place))
                .child(toggle(words.reduce, words.reduce_hint, state.reduce))
                .child(toggle(words.race, words.race_hint, state.race)),
        );
    let mounts = c.roster.items.iter().filter(|i| i.kind == HORSE);
    let mounts = mounts.map(|i| SelectItem::new(i.id.clone(), format!("{}  {}", i.name, i.id)));
    let mounts: Vec<_> = std::iter::once(SelectItem::new("none", words.mount_none))
        .chain(mounts)
        .collect();
    if mounts.len() > 1 {
        let mounts = stored(mounts);
        let pick = choice(
            words.mount,
            move || mounts.get(),
            move || {
                Some(state.mount.get())
                    .filter(|m| !m.is_empty())
                    .unwrap_or("none".into())
            },
            true,
            move |next| {
                let next = if next == "none" { "" } else { next };
                state.mount.set(next.to_owned());
            },
        );
        body = body
            .child(field(words.mount, pick).tooltip(hint(words.mount_hint)))
            .child(when(
                move || !state.mount.with(String::is_empty),
                move || {
                    field(
                        words.seat,
                        number(
                            words.seat,
                            words.seat_auto,
                            2,
                            move || state.seat.get(),
                            move |v| state.seat.set(v),
                        ),
                    )
                },
            ));
    }
    body
}

/// 骨骼、大小和换算中丢掉的内容。
fn summary(checked: &Checked) -> View {
    let Checked { report, warnings } = checked;
    let words = &tr().creature;
    let size = report.size.map(|v| format!("{v:.2}")).join(" × ");
    let head = (words.summary)(report.bones, report.triangles, &size);
    let mut body = nsh_core::prelude::view()
        .test_id("report")
        .gap(px(5.))
        .child(text(head).text_sm());
    if !report.helpers.is_empty() {
        body = body.child(muted((words.helpers)(report.helpers.len())));
    }
    if !report.moved.is_empty() {
        let moved = report.moved.iter();
        let moved = moved.map(|(bone, parent)| format!("{bone}{}{parent}", words.to));
        let moved = moved.collect::<Vec<_>>().join(", ");
        body = body.child(muted((words.moved)(&moved)));
    }
    if !report.shapes.is_empty() {
        body = body.child(muted((words.shapes)(&report.shapes.join(", "))));
    }
    for warning in warnings {
        body = body.child(
            text(warning.clone())
                .text_xs()
                .text_color(move || theme().primary),
        );
    }
    body
}

/// 对照表的一行文字。
fn cells(cells: [(String, f32); 4]) -> View {
    let mut line = nsh_core::prelude::view()
        .flex_row()
        .items_center()
        .gap(px(8.));
    for (cell, width) in cells {
        line = line.child(muted(cell).number_of_lines(1).tabular_nums().w(px(width)));
    }
    line
}

/// 文件里的每段动画，导入与否和动作的名称。
fn clips(state: State) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    const WIDTHS: [f32; 4] = [110., 126., 34., 70.];
    let titles = [words.clip, words.length, words.loops, words.error];
    let titles: [_; 4] = std::array::from_fn(|i| (titles[i].to_owned(), WIDTHS[i]));
    let head = move || {
        row()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(row().w(px(28.)))
            .child(cells(titles.clone()))
            .child(muted(words.action).flex_1())
    };
    let read = move |at: usize| state.lines.with(|l| l.get(at).cloned());
    row()
        .child(when(move || !state.lines.with(Vec::is_empty), head))
        .child(each(
            move || (0..state.lines.with(Vec::len)).collect::<Vec<_>>(),
            |at| *at,
            move |at, _| {
                let at = untracked(|| at.get());
                let clip = untracked(|| read(at)).map_or(String::new(), |l| l.act.clip);
                let on = move || read(at).is_some_and(|l| l.on);
                let name = move || read(at).map_or(String::new(), |l| l.act.name);
                let details = dynamic(move || {
                    let line = read(at)?;
                    let error = (line.frames > 0).then(|| (words.error_value)(line.error));
                    let length =
                        (line.frames > 0).then(|| (words.length_value)(line.frames, line.seconds));
                    Some(cells([
                        (line.act.clip.clone(), WIDTHS[0]),
                        (length.unwrap_or_default(), WIDTHS[1]),
                        (
                            if line.act.cyclic.unwrap_or(line.looped) {
                                "✓"
                            } else {
                                ""
                            }
                            .into(),
                            WIDTHS[2],
                        ),
                        (error.unwrap_or_default(), WIDTHS[3]),
                    ]))
                });
                row()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .py(px(3.))
                    .child(
                        row()
                            .w(px(28.))
                            .h(px(28.))
                            .items_center()
                            .justify_center()
                            .role(AccessibilityRole::Checkbox)
                            .label((words.use_clip)(&clip))
                            .accessibility_state(move || AccessibilityState {
                                selected: on(),
                                ..Default::default()
                            })
                            .rounded(px(6.))
                            .hover(|s| s.bg(move || theme().secondary))
                            .on_press(move || {
                                state.lines.update(|lines| {
                                    // 至少留下一段，全部去掉等于全部导入
                                    let others = lines.iter().filter(|l| l.on).count() > 1;
                                    let line = &mut lines[at];
                                    line.on = !line.on || !others;
                                });
                            })
                            .child(text(move || if on() { "✓" } else { "＋" }).text_sm()),
                    )
                    .child(details)
                    .child(
                        row().flex_1().child(
                            text_entry(words.action, "")
                                .label((words.name_of)(&clip))
                                .value(name)
                                .on_change(move |next: &str| {
                                    state.lines.update(|l| l[at].act.name = next.to_owned());
                                }),
                        ),
                    )
            },
        ))
        .child(when(
            move || {
                state
                    .checked
                    .with(|c| c.as_ref().is_some_and(|c| c.report.clips.is_empty()))
            },
            move || muted(words.no_clips),
        ))
}
