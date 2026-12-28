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
    import::{BONES, Found, Grips, Report, Track, WIDE},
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

/// 导入过的模型，生物在前。生物和机械可以同名，机械的键带前缀。
fn imports(c: &Library) -> impl Iterator<Item = (String, &Creature)> {
    let creatures = c.creatures().iter().map(|x| (x.name.clone(), x));
    creatures.chain(c.machines().iter().map(|x| (key(&x.name, true), x)))
}

fn key(name: &str, machine: bool) -> String {
    format!("{}{name}", if machine { "machine:" } else { "" })
}

fn find<'a>(c: &'a Library, key: &str) -> Option<&'a Creature> {
    imports(c).find(|x| x.0 == key).map(|x| x.1)
}

/// 来源文件的完整路径只记在本机，不写进 MOD。
fn place(c: &Library, key: &str) -> String {
    format!("creature:{}:{key}", c.directories().0.display())
}

fn picker(title: String) -> impl Future<Output = Option<PathBuf>> {
    let answer = file_dialog()
        .title(title)
        .filter(FileFilter::new(tr().creature.kinds, KINDS))
        .open_file();
    async move { answer.await.ok().flatten() }
}

/// 上次导入用的文件，不在原处时请用户选择。
async fn source(c: &Library, key: &str, file: &str) -> Option<PathBuf> {
    let known = Storage::get_item(&place(c, key)).map(PathBuf::from);
    match known.filter(|p| p.is_file()) {
        Some(path) => Some(path),
        None => picker((tr().creature.pick_again)(file)).await,
    }
}

/// 沿用上次设置的重新导入，还没有指定文件。
fn again(c: &Library, creature: &Creature) -> Request {
    let archive = creature.archive(c);
    let mut settings = creature.settings.clone();
    settings.replace = true;
    Request {
        create: archive.is_none(),
        archive: archive.unwrap_or_else(|| format!("{}.brf", creature.name)),
        name: Some(creature.name.clone()),
        material: creature.material.clone(),
        shader: creature.shader.clone(),
        import: Some(settings),
        ..Request::new(Op::Model)
    }
}

/// 每段动画各成一个动作时，计划里写下的动作。
fn spelled(plan: &Plan, shots: &[Shot]) -> Vec<Act> {
    let word = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
    let rows = plan.mapping.iter().filter(|m| m["kind"] == "animation");
    // 骑手的动画也在里面，它们的来源不是文件里的动画
    rows.filter(|m| shots.iter().any(|c| m["from"] == c.name))
        .map(|m| Act {
            name: word(&m["to"]),
            clip: word(&m["from"]),
            ..Act::default()
        })
        .collect()
}

/// 文件里的一段动画。
#[derive(Clone, PartialEq)]
struct Shot {
    name: String,
    frames: usize,
    seconds: f64,
    looped: bool,
    /// 换算成骨骼动画后皮肤偏离多少厘米，硬零件没有误差。
    error: Option<f64>,
}

/// 一次检查的结果。
#[derive(PartialEq)]
struct Checked {
    report: Report,
    /// 拆成零件时的零件数。
    parts: Option<usize>,
    shots: Vec<Shot>,
    warnings: Vec<String>,
}

impl Checked {
    fn new(plan: &Plan) -> Self {
        let json = plan.report.clone().unwrap_or_default();
        let warnings = plan.warnings.iter();
        // 朝向另有一个按钮
        let warnings = warnings.filter(|w| !w.starts_with("模型没有面朝前方"));
        let warnings = warnings.map(|w| say(w)).collect();
        let Some(parts) = json["parts"].as_array() else {
            let report: Report = serde_json::from_value(json).unwrap_or_default();
            let shot = |t: &Track| Shot {
                name: t.name.clone(),
                frames: t.frames,
                seconds: t.seconds,
                looped: t.looped,
                error: Some(t.error_cm),
            };
            return Self {
                parts: None,
                shots: report.clips.iter().map(shot).collect(),
                warnings,
                report,
            };
        };
        let shot = |t: &serde_json::Value| Shot {
            name: t["name"].as_str().unwrap_or_default().to_owned(),
            frames: t["frames"].as_u64().unwrap_or_default() as usize,
            seconds: t["seconds"].as_f64().unwrap_or_default(),
            looped: t["looped"] == true,
            error: None,
        };
        let size = std::array::from_fn(|i| json["size"][i].as_f64().unwrap_or_default());
        let shots = json["clips"].as_array().into_iter().flatten();
        Self {
            parts: Some(parts.len()),
            shots: shots.map(shot).collect(),
            warnings,
            report: Report {
                size,
                ..Report::default()
            },
        }
    }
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
            None => plan(&library, &base, None).map(|p| spelled(&p, &Checked::new(&p).shots)),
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
    let mut known = imports(&c);
    let replace = known.find(|x| x.1.source == label).map(|x| x.0);
    let draft = Draft { file, replace };
    model.dialog.set(Some(Dialog::Creature(draft)));
}

/// 当前网格所属的已导入模型。
pub fn current(model: Model, c: &Library) -> Option<String> {
    let id = untracked(|| {
        let mesh = model.page.get() == Page::Mesh;
        model.selection.with(|s| s.current).filter(|_| mesh)
    })?;
    let name = &c.meshes.get(id)?.record.name;
    let own = |x: &Creature| {
        let mut meshes = x.records.get("mesh").into_iter().flatten();
        meshes.any(|m| m == name)
    };
    imports(c).find(|x| own(x.1)).map(|x| x.0)
}

/// 重新导入当前网格所属的模型。
pub fn reopen(model: Model) {
    let Some(c) = model.current() else { return };
    let Some(key) = current(model, &c) else {
        return;
    };
    model.task(async move {
        let Some(known) = find(&c, &key) else { return };
        let Some(file) = source(&c, &key, &known.source).await else {
            return;
        };
        let replace = Some(key);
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
    error: Option<f64>,
}

impl Line {
    fn new(act: Act, on: bool) -> Self {
        Self {
            on,
            act,
            frames: 0,
            seconds: 0.,
            looped: false,
            error: None,
        }
    }

    fn measure(&mut self, shot: &Shot) {
        (self.frames, self.seconds) = (shot.frames, shot.seconds);
        (self.looped, self.error) = (shot.looped, shot.error);
    }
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
    /// 骨骼上限放宽到 64 根以上。
    wide: Signal<bool>,
    race: Signal<bool>,
    /// 拆成零件，不能与种族和坐骑同时用。
    machine: Signal<bool>,
    mount: Signal<String>,
    seat: Signal<Option<f64>>,
    /// 用户指定的头、左手和右手，空表示按名称判断。
    grips: [Signal<Option<String>>; 3],
    /// 上次检查采用的骨骼。指定错误时还能从清单里另选。
    found: Signal<Option<Found>>,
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
            wide: signal(false),
            race: signal(false),
            machine: signal(false),
            mount: signal(String::new()),
            seat: signal(None),
            grips: [signal(None), signal(None), signal(None)],
            found: signal(None),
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
        let creature = find(c, name);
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
            self.wide.set(options.max_bones > BONES);
            self.race.set(settings.race);
            self.machine.set(settings.machine);
            let Grips {
                head,
                left_hand,
                right_hand,
            } = settings.grips.clone();
            for (grip, name) in self.grips.into_iter().zip([head, left_hand, right_hand]) {
                grip.set(name);
            }
            self.found.set(None);
            self.mount.set(settings.mount.clone().unwrap_or_default());
            self.seat.set(settings.seat.map(f64::from));
            let acts = settings.actions.iter().flatten();
            let lines = acts.map(|act| Line::new(act.clone(), true));
            self.lines.set(lines.collect());
            self.base.set(settings);
        });
    }

    fn request(self, c: &Library) -> Request {
        let creature = find(c, &self.target.get());
        let name = self.name.get().trim().to_owned();
        let mut settings = self.base.get();
        let lines = self.lines.get();
        let options = &mut settings.options;
        let amount = self.amount.get();
        options.height = amount.filter(|_| self.sizing.get() == Sizing::Height);
        options.scale = amount.filter(|_| self.sizing.get() == Sizing::Scale);
        (options.turn, options.fps) = (self.turn.get(), self.fps.get());
        (options.in_place, options.reduce) = (self.in_place.get(), self.reduce.get());
        // 设置文件里写了别的上限时，开关没有改动就保持原样
        let wide = self.wide.get();
        if wide != (options.max_bones > BONES) {
            options.max_bones = if wide { WIDE } else { BONES };
        }
        let off = lines.iter().any(|l| !l.on);
        let kept = lines.iter().filter(|l| l.on);
        options.clips = kept
            .clone()
            .filter(|_| off)
            .map(|l| l.act.clip.clone())
            .collect();
        options.clips.sort_unstable();
        options.clips.dedup();
        settings.machine = self.machine.get();
        settings.race = self.race.get();
        settings.mount = Some(self.mount.get()).filter(|m| !m.is_empty());
        settings.seat = self.seat.get().map(|v| v as f32);
        let [head, left_hand, right_hand] = self.grips.map(|g| g.get());
        settings.grips = Grips {
            head,
            left_hand,
            right_hand,
        };
        if settings.machine {
            settings.actions = None;
        } else if lines.iter().any(|l| !l.act.name.is_empty()) {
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
    fn fill(self, shots: &[Shot], spelled: &[Act]) {
        let fresh = untracked(|| self.lines.with(Vec::is_empty));
        let kept = untracked(|| self.base.with(|b| b.options.clips.clone()));
        self.lines.update(|lines| {
            for shot in shots {
                let named = spelled.iter().find(|a| a.clip == shot.name);
                let mut found = false;
                for line in lines.iter_mut().filter(|l| l.act.clip == shot.name) {
                    line.measure(shot);
                    // 从拆成零件改回来时补上动作名
                    if let Some(named) = named.filter(|_| line.act.name.is_empty()) {
                        line.act.name.clone_from(&named.name);
                    }
                    found = true;
                }
                if !found {
                    let on = fresh && (kept.is_empty() || kept.contains(&shot.name));
                    let act = named.cloned().unwrap_or_else(|| Act {
                        clip: shot.name.clone(),
                        ..Act::default()
                    });
                    let mut line = Line::new(act, on);
                    line.measure(shot);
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
                let checked = Checked::new(&plan);
                let acts = spelled(&plan, &checked.shots);
                Ok::<_, anyhow::Error>((checked, acts))
            });
            match result.await.map_err(anyhow::Error::from).flatten() {
                Ok((checked, acts)) => batch(|| {
                    state.steps.note.set(String::new());
                    state.fill(&checked.shots, &acts);
                    state.found.set(checked.report.grips.clone());
                    state.checked.set(Some(Arc::new(checked)));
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
            let machine = request.import.as_ref().is_some_and(|i| i.machine);
            let key = key(request.name.as_deref().unwrap_or_default(), machine);
            if let Some(file) = &request.file
                && let Err(e) = Storage::set_item(place(c, &key), file.display().to_string())
            {
                log::warn!("source path not saved: {e}");
            }
            reveal(model, c, &key);
        },
    )
}

/// 导入后显示整个模型，播放它的第一个动作。机械的零件各有自己的原点，只显示第一个。
fn reveal(model: Model, c: &Library, key: &str) {
    let Some(creature) = find(c, key) else { return };
    let machine = creature.settings.machine;
    let mut meshes = creature.records.get("mesh").into_iter().flatten();
    let own = |m: &&String| machine || m.split('.').next() == Some(&creature.name);
    let Some(first) = meshes.find(own) else {
        return;
    };
    let Some(id) = c.meshes.iter().position(|m| m.record.name == *first) else {
        return;
    };
    if machine {
        model.rigged.set(false);
        return model.go(Page::Mesh, Some(id));
    }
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
    let known: Vec<_> = imports(c).map(|(key, x)| (key, x.name.clone())).collect();
    if !known.is_empty() {
        let names = stored(known);
        let library = c.clone();
        fields = fields.child(field(
            words.target,
            choice(
                words.target,
                move || {
                    let known = names.get().into_iter();
                    let known =
                        known.map(|(key, name)| SelectItem::new(key, (words.replace)(&name)));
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
    let mounts = c.roster.items.iter().filter(|i| i.kind == HORSE);
    let mounts = mounts.map(|i| SelectItem::new(i.id.clone(), format!("{}  {}", i.name, i.id)));
    let mounts: Vec<_> = std::iter::once(SelectItem::new("none", words.mount_none))
        .chain(mounts)
        .collect();
    let mounts = stored(mounts);
    row()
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
        .child(dynamic(move || {
            // 换另一种做法会换掉已有内容的种类，重新导入时不提供
            let fresh = state.target.with(String::is_empty);
            let machine = state.machine.get();
            let toggle = |label: &'static str, about: &'static str, on: Signal<bool>| {
                action(label, move || on.get(), move || on.update(|v| *v = !*v))
                    .tooltip(hint(about))
            };
            let mut line = row().flex_row().flex_wrap().gap(px(6.));
            if !machine {
                line = line
                    .child(toggle(words.in_place, words.in_place_hint, state.in_place))
                    .child(toggle(words.reduce, words.reduce_hint, state.reduce))
                    .child(toggle(words.wide, words.wide_hint, state.wide))
                    .child(toggle(words.race, words.race_hint, state.race));
            }
            if fresh {
                line = line.child(
                    action(
                        words.machine,
                        move || state.machine.get(),
                        move || {
                            batch(|| {
                                state.machine.update(|v| *v = !*v);
                                state.race.set(false);
                                state.mount.set(String::new());
                            });
                        },
                    )
                    .tooltip(hint(words.machine_hint)),
                );
            }
            let body = row().gap(px(9.)).child(line);
            if machine {
                return Some(body.child(muted(words.machine_hint)));
            }
            Some(body.child(grips(state)).child(mount(state, mounts)))
        }))
}

/// 同一个朝向的角度，超过半圈时写成反方向。
fn half_turn(degrees: f64) -> f64 {
    let turn = degrees.rem_euclid(360.);
    if turn > 180. { turn - 360. } else { turn }
}

/// 头盔和武器用哪根骨骼，没有认出或认错时可以另选。
fn grips(state: State) -> impl IntoElement {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    dynamic(move || {
        let found = state.found.get().filter(|_| state.race.get())?;
        let bones = stored(found.bones.clone());
        let mut body = row().test_id("grips").gap(px(9.)).child(muted(words.grips));
        let picked = [found.head, found.left_hand, found.right_hand];
        let labels = [words.head, words.left_hand, words.right_hand];
        for ((label, picked), grip) in labels.into_iter().zip(picked).zip(state.grips) {
            let guess = stored(picked);
            body = body.child(field(
                label,
                choice(
                    label,
                    move || {
                        let guess = guess.get().filter(|_| grip.with(Option::is_none));
                        let auto = (words.auto)(guess.as_deref().unwrap_or(words.unknown));
                        let bones = bones.get().into_iter();
                        std::iter::once(SelectItem::new("", auto))
                            .chain(bones.map(|b| SelectItem::new(b.clone(), b)))
                            .collect()
                    },
                    move || grip.get().unwrap_or_default(),
                    true,
                    move |next| grip.set(Some(next.to_owned()).filter(|n| !n.is_empty())),
                ),
            ));
        }
        if let Some(turn) = found.turn.map(half_turn) {
            body = body.child(
                row()
                    .flex_row()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        text(words.facing)
                            .text_sm()
                            .text_color(move || theme().primary),
                    )
                    .child(action(
                        (words.turn_more)(turn),
                        || true,
                        move || {
                            batch(|| {
                                state.turn.update(|t| *t = half_turn(*t + turn));
                                state.found.update(|f| {
                                    if let Some(f) = f {
                                        f.turn = None;
                                    }
                                });
                            });
                        },
                    )),
            );
        }
        if found.split {
            body = body.child(muted(words.split));
        }
        Some(body)
    })
}

/// 登记成坐骑时复制哪一件的属性。目标没有坐骑时不提供。
fn mount(state: State, mounts: Stored<Vec<SelectItem>>) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    if mounts.with(|m| m.len() < 2) {
        return row();
    }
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
    row()
        .gap(px(9.))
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
        ))
}

/// 骨骼、大小和换算中丢掉的内容。
fn summary(checked: &Checked) -> View {
    let Checked {
        report, warnings, ..
    } = checked;
    let words = &tr().creature;
    let size = report.size.map(|v| format!("{v:.2}")).join(" × ");
    let head = match checked.parts {
        Some(parts) => (words.parts)(parts, &size),
        None => (words.summary)(report.bones, report.triangles, &size),
    };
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
fn cells(cells: [String; 4], machine: bool) -> View {
    // 名称、长度、循环和误差，硬零件没有误差
    const WIDTHS: [f32; 4] = [110., 126., 34., 70.];
    let shown = if machine { 3 } else { 4 };
    let mut line = nsh_core::prelude::view()
        .flex_row()
        .items_center()
        .gap(px(8.));
    for (cell, width) in cells.into_iter().zip(WIDTHS).take(shown) {
        line = line.child(muted(cell).number_of_lines(1).tabular_nums().w(px(width)));
    }
    line
}

/// 文件里的每段动画，导入与否和动作的名称。
fn clips(state: State) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().creature;
    let machine = move || state.machine.get();
    let head = dynamic(move || {
        if state.lines.with(Vec::is_empty) {
            return None;
        }
        let titles = [words.clip, words.length, words.loops, words.error];
        let line = row()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(row().w(px(28.)))
            .child(cells(titles.map(str::to_owned), machine()));
        if machine() {
            return Some(line);
        }
        Some(line.child(muted(words.action).flex_1()))
    });
    let read = move |at: usize| state.lines.with(|l| l.get(at).cloned());
    row()
        .child(head)
        .child(each(
            move || {
                state.lines.with(|lines| {
                    let clips = lines.iter().map(|l| l.act.clip.clone());
                    clips.enumerate().collect::<Vec<_>>()
                })
            },
            Clone::clone,
            move |line, _| {
                let (at, clip) = untracked(|| line.get());
                let on = move || read(at).is_some_and(|l| l.on);
                let name = move || read(at).map_or(String::new(), |l| l.act.name);
                let details = dynamic(move || {
                    let line = read(at)?;
                    let error = line.error.map(words.error_value);
                    let length =
                        (line.frames > 0).then(|| (words.length_value)(line.frames, line.seconds));
                    let looped = line.act.cyclic.unwrap_or(line.looped);
                    let texts = [
                        line.act.clip.clone(),
                        length.unwrap_or_default(),
                        if looped { "✓" } else { "" }.to_owned(),
                        error.unwrap_or_default(),
                    ];
                    Some(cells(texts, machine()))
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
                    .child(when(
                        move || !machine(),
                        move || {
                            text_entry(words.action, "")
                                .label((words.name_of)(&clip))
                                .value(name)
                                .on_change(move |next: &str| {
                                    state.lines.update(|l| l[at].act.name = next.to_owned());
                                })
                                .flex_1()
                        },
                    ))
            },
        ))
        .child(dynamic(move || {
            let still = |c: &Option<Arc<Checked>>| c.as_ref().is_some_and(|c| c.shots.is_empty());
            state.checked.with(still).then(|| {
                muted(if machine() {
                    words.no_clips_machine
                } else {
                    words.no_clips
                })
            })
        }))
}
