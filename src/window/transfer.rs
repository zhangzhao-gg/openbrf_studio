/*
 * [INPUT]: 资源操作请求、目标资源包和用户填写的参数
 * [OUTPUT]: 逐文件的变更预览和确认后的写入
 * [POS]: 编辑、导入、跨 MOD 粘贴与撤销重做共用的表单
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    commands::choose_folder,
    dialogs::Dialog,
    filter::{self, Filter, Page, Scope},
    merge,
    model::{Library, Model},
    widgets::{action, choice, entry, field, muted, primary, rule, scroller, segments, suggest},
    words::{explain, say, tr},
};
use crate::{
    Material,
    transfer::{Merge, Op, Plan, Request, transfer_current},
};
use nsh_base::{SelectItem, theme};
use nsh_core::prelude::*;
use std::{path::PathBuf, sync::Arc};

/// 一次资源操作的初始内容。
#[derive(Clone, PartialEq)]
pub struct Form {
    request: Request,
    /// 预先选中的目标资源包。
    archive: Option<String>,
    /// 内容包的名称、来源和数量。
    about: String,
}

/// 打开表单，`archive` 是预先选中的目标资源包。
pub fn open(model: Model, request: Request, archive: Option<String>) {
    explained(model, request, archive, String::new());
}

/// 打开表单，并在最前面说明要写入的内容。
pub fn explained(model: Model, request: Request, archive: Option<String>, about: String) {
    let form = Form {
        request,
        archive,
        about,
    };
    model.dialog.set(Some(Dialog::Form(Box::new(form))));
}

/// 粘贴装备时把哪些定义一起带过去。
#[derive(Clone, Copy, PartialEq)]
enum Bring {
    Assets,
    Items,
    Troops,
}

impl Form {
    pub fn title(&self) -> String {
        match self.request.op {
            Op::New => tr().transfer.new,
            Op::SaveAs => tr().transfer.save_as,
            Op::Copy => tr().transfer.copy,
            Op::Full => tr().transfer.full,
            Op::Cut => tr().transfer.cut,
            Op::Action => tr().transfer.action,
            Op::Duplicate => tr().transfer.duplicate,
            Op::Rename => tr().transfer.rename,
            Op::Delete => tr().transfer.delete,
            Op::Material => tr().transfer.material,
            Op::Update => tr().transfer.update,
            Op::Dds => tr().transfer.dds,
            Op::Obj => tr().transfer.obj,
            Op::Smd => tr().transfer.smd,
            Op::Model => tr().transfer.model,
            Op::Acts => tr().transfer.acts,
            Op::Bodies => tr().transfer.bodies,
            Op::Merge => tr().transfer.merge,
            Op::Undo => tr().transfer.undo,
            Op::Redo => tr().transfer.redo,
        }
        .to_owned()
    }

    /// 选中的第一条记录。
    fn subject(&self, c: &Library) -> Option<(Page, usize)> {
        let p = &self.request.pick;
        [
            (Page::Mesh, p.meshes.first()),
            (Page::Material, p.materials.first()),
            (Page::Texture, p.textures.first()),
            (Page::Item, p.items.first()),
        ]
        .into_iter()
        .find_map(|(page, id)| Some((page, *id?)))
        .filter(|&(page, id)| filter::exists(c, page, id))
    }
}

const NEW: &str = "\u{0}new";
/// 新包的默认名称。
const IMPORTED: &str = "studio_import.brf";

/// 材质参数的文本框内容。
#[derive(Clone, Copy)]
struct Parameters {
    shader: Signal<String>,
    flags: Signal<String>,
    maps: [Signal<String>; 5],
    specular: Signal<String>,
}

impl Parameters {
    fn new(old: Option<&Material>) -> Self {
        let map = |i: usize| signal(old.map_or("none".to_owned(), |m| m.maps[i].clone()));
        Self {
            shader: signal(old.map_or("simple_shader".into(), |m| m.shader.clone())),
            flags: signal(format!("{:#x}", old.map_or(0, |m| m.flags))),
            maps: [map(0), map(1), map(2), map(3), map(4)],
            specular: signal(
                old.map_or([0.; 4], |m| m.specular)
                    .map(|v| v.to_string())
                    .join("  "),
            ),
        }
    }

    fn apply(self, request: &mut Request) -> Result<(), String> {
        let text = |s: Signal<String>| untracked(|| s.get()).trim().to_owned();
        let flags = text(self.flags);
        let parsed = match flags.strip_prefix("0x").or(flags.strip_prefix("0X")) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => flags.parse(),
        };
        request.flags = Some(parsed.map_err(|_| tr().transfer.bad_flags)?);
        let specular: Vec<f32> = text(self.specular)
            .split([' ', ',', '\t'])
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()
            .ok_or(tr().transfer.bad_specular)?;
        request.specular = Some(
            specular
                .try_into()
                .map_err(|_| tr().transfer.bad_specular)?,
        );
        request.shader = Some(text(self.shader));
        request.maps = Some(self.maps.map(|m| match text(m) {
            name if name.is_empty() => "none".to_owned(),
            name => name,
        }));
        Ok(())
    }

    fn view(self, c: &Library, active: Signal<Option<&'static str>>) -> View {
        let mut shaders: Vec<_> = c.materials().map(|m| m.record.shader.clone()).collect();
        shaders.sort_unstable();
        shaders.dedup();
        let shaders = stored(Arc::new(shaders));
        let mut textures: Vec<_> = c
            .images
            .iter()
            .map(|t| {
                let name = &t.name;
                match name
                    .len()
                    .checked_sub(4)
                    .and_then(|at| name.split_at_checked(at))
                {
                    Some((stem, tail)) if tail.eq_ignore_ascii_case(".dds") => stem.to_owned(),
                    _ => name.clone(),
                }
            })
            .collect();
        textures.push("none".into());
        textures.sort_unstable();
        textures.dedup();
        let textures = stored(Arc::new(textures));
        let mut form = view()
            .gap(px(8.))
            .child(field(
                tr().common.shader,
                suggest(
                    tr().common.shader,
                    self.shader,
                    "",
                    move || shaders.get(),
                    active,
                ),
            ))
            .child(field(
                tr().common.flags,
                entry(tr().common.flags, self.flags, "0x0"),
            ));
        for (label, map) in tr().common.slots.into_iter().zip(self.maps) {
            form = form.child(field(
                label,
                suggest(label, map, "none", move || textures.get(), active),
            ));
        }
        form.child(field(
            tr().transfer.gloss,
            entry(tr().transfer.gloss, self.specular, "0  0  0  0"),
        ))
    }
}

struct Preview {
    request: Request,
    plan: Plan,
}

#[derive(Clone, Copy)]
struct State {
    archive: Signal<String>,
    package: Signal<String>,
    from: Signal<String>,
    name: Signal<String>,
    warband: Signal<bool>,
    material: Signal<String>,
    skeleton: Signal<String>,
    bring: Signal<Bring>,
    replace: Signal<bool>,
    steps: Steps,
}

/// 填写、核对到写入的进度，各表单共用。
#[derive(Clone, Copy)]
pub struct Steps {
    pub note: Signal<String>,
    busy: Signal<bool>,
    /// 核对之后可以返回修改。
    back: bool,
    /// 跨 MOD 剪切的历史需要用户指出原来源。
    source: Signal<Option<PathBuf>>,
    lost: Signal<bool>,
    preview: Signal<Option<Arc<Preview>>>,
}

impl Steps {
    pub fn new(busy: Signal<bool>) -> Self {
        Self {
            note: signal(String::new()),
            busy,
            back: true,
            source: signal(None),
            lost: signal(false),
            preview: signal(None),
        }
    }

    /// 核对填写的内容，填错时说明原因。
    fn propose(self, c: &Library, request: Result<Request, String>) {
        match request {
            Ok(request) => calculate(self, c.clone(), request),
            Err(e) => self.note.set(e),
        }
    }
}

impl PartialEq for Preview {
    fn eq(&self, other: &Self) -> bool {
        self.plan.token == other.plan.token
    }
}

pub fn form(model: Model, form: &Form, busy: Signal<bool>) -> View {
    let row = nsh_core::prelude::view;
    let Some(c) = model.current() else {
        return row();
    };
    let op = form.request.op;
    let subject = form.subject(&c);
    let selected = subject.and_then(|(page, id)| filter::name(&c, page, id));
    let old = subject
        .filter(|&(page, _)| page == Page::Material)
        .and_then(|(_, id)| c.material(id))
        .map(|m| &m.record);
    let stem = form
        .request
        .file
        .as_ref()
        .and_then(|f| f.file_stem())
        .map(|s| s.to_string_lossy().into_owned());
    let packages: Vec<_> = c
        .summary
        .archives
        .iter()
        .filter(|a| a.editable)
        .map(|a| a.file.clone())
        .collect();
    let preferred = form.archive.clone().filter(|a| packages.contains(a));
    // 目标已经由请求决定，不再选择资源包
    let in_place = !matches!(
        op,
        Op::New
            | Op::SaveAs
            | Op::Copy
            | Op::Full
            | Op::Cut
            | Op::Action
            | Op::Duplicate
            | Op::Material
            | Op::Dds
            | Op::Obj
            | Op::Smd
            | Op::Merge
    );
    let wanted = &form.request.pick;
    let (gear, troop) = (!wanted.items.is_empty(), wanted.troop.is_some());
    let from = form.request.source.as_deref();
    let foreign = from.is_some_and(|s| s != c.directories().0);
    // 同一个 MOD 里已经有这些定义
    let definable = op == Op::Full && foreign && (gear || troop);
    let folder = from.and_then(|s| s.file_name());
    let label = folder.map_or(String::new(), |n| n.to_string_lossy().into_owned());
    let state = State {
        archive: signal(preferred.clone().unwrap_or(NEW.into())),
        package: signal(match op {
            Op::Merge => form.request.archive.clone(),
            _ => IMPORTED.to_owned(),
        }),
        bring: signal(Bring::Assets),
        replace: signal(false),
        from: signal(preferred.or(packages.first().cloned()).unwrap_or_default()),
        name: signal(match op {
            Op::Rename => selected.clone().unwrap_or_default(),
            _ => stem.unwrap_or_default(),
        }),
        warband: signal(true),
        skeleton: signal(String::new()),
        material: signal(match subject {
            _ if op == Op::Smd => String::new(),
            Some((Page::Mesh, id)) => c.meshes[id].record.material.clone(),
            _ => c
                .materials()
                .next()
                .map_or(String::new(), |m| m.record.name.clone()),
        }),
        steps: Steps {
            back: !in_place || matches!(op, Op::Rename | Op::Update),
            ..Steps::new(busy)
        },
    };
    let parameters = matches!(op, Op::Material | Op::Update)
        .then(|| Parameters::new(old.filter(|_| op == Op::Update)));
    let active = signal(None);
    let fresh = matches!(op, Op::New | Op::SaveAs);

    let picked = form.request.pick.meshes.len();
    let (source, file) = (form.request.source.clone(), form.request.file.clone());
    let library = c.clone();
    let about = form.about.clone();
    let merged = Merge::archive(&label);
    let names = stored(packages);
    // 填写的内容保存在 state 里，返回修改时重新摆出
    let fields = move || {
        let c = &library;
        let mut fields = nsh_core::prelude::view().gap(px(8.));
        if let Some(source) = &source {
            fields = fields.child(muted((tr().transfer.from)(&source.display().to_string())));
        }
        if let Some(file) = &file {
            fields = fields.child(muted(file.display().to_string()));
        }
        if !about.is_empty() {
            fields = fields.child(text(about.clone()).text_sm());
        }
        if definable {
            fields = fields.child(definitions(state, (gear, troop), merged.clone(), names));
        }
        if op == Op::Merge {
            fields = fields
                .child(muted(tr().transfer.bring_hint))
                .child(replacing(state));
        }
        if matches!(op, Op::Delete | Op::Rename) {
            let name = selected.clone().unwrap_or_default();
            let what = if picked > 1 {
                (tr().transfer.many)(&name, picked)
            } else {
                name
            };
            fields = fields.child(muted((tr().transfer.records_only)(&what)));
        }
        if op == Op::Action {
            fields = fields.child(muted(tr().transfer.action_hint.to_owned()));
        }
        if op == Op::Cut {
            fields = fields.child(muted(tr().transfer.cut_hint.to_owned()));
        }
        if op == Op::Update {
            fields = fields.child(
                text(selected.clone().unwrap_or_default()).font_weight(FontWeight::SEMIBOLD),
            );
        }
        if !in_place {
            if !fresh {
                fields = fields.child(field(
                    tr().transfer.target,
                    choice(
                        tr().transfer.target,
                        move || {
                            std::iter::once(SelectItem::new(NEW, tr().transfer.new_package))
                                .chain(
                                    names
                                        .get()
                                        .into_iter()
                                        .map(|n| SelectItem::new(n.clone(), n)),
                                )
                                .collect()
                        },
                        move || state.archive.get(),
                        true,
                        move |next| state.archive.set(next.to_owned()),
                    ),
                ));
            }
            fields = fields.child(when(
                move || fresh || state.archive.with(|a| a == NEW),
                move || {
                    nsh_core::prelude::view()
                        .gap(px(6.))
                        .child(field(
                            tr().transfer.package_name,
                            entry(
                                tr().transfer.package_name,
                                state.package,
                                "studio_import.brf",
                            ),
                        ))
                        .child(muted(
                            if op == Op::SaveAs {
                                tr().transfer.save_as_hint
                            } else {
                                tr().transfer.new_hint
                            }
                            .to_owned(),
                        ))
                },
            ));
            if op == Op::SaveAs {
                fields = fields.child(field(
                    tr().transfer.save_from,
                    choice(
                        tr().transfer.save_from,
                        move || {
                            let names = names.get().into_iter();
                            names.map(|n| SelectItem::new(n.clone(), n)).collect()
                        },
                        move || state.from.get(),
                        true,
                        move |next| state.from.set(next.to_owned()),
                    ),
                ));
            }
        }
        if matches!(op, Op::Rename | Op::Material | Op::Dds | Op::Obj | Op::Smd) {
            fields = fields.child(field(
                tr().common.name,
                entry(tr().common.name, state.name, tr().transfer.name_hint),
            ));
        }
        if op == Op::New {
            fields = fields.child(field(
                tr().transfer.format,
                choice(
                    tr().transfer.format,
                    || {
                        vec![
                            SelectItem::new("1", "Warband v1"),
                            SelectItem::new("0", "Mount & Blade"),
                        ]
                    },
                    move || if state.warband.get() { "1" } else { "0" }.to_owned(),
                    false,
                    move |next| state.warband.set(next == "1"),
                ),
            ));
        }
        if op == Op::Obj {
            let mut names: Vec<_> = c.materials().map(|m| m.record.name.clone()).collect();
            names.dedup();
            let names = stored(Arc::new(names));
            fields = fields
                .child(field(
                    tr().transfer.use_material,
                    suggest(
                        tr().transfer.use_material,
                        state.material,
                        "",
                        move || names.get(),
                        active,
                    ),
                ))
                .child(muted(tr().transfer.obj_hint.to_owned()));
        }
        if op == Op::Smd {
            let mut names: Vec<_> = c.materials().map(|m| m.record.name.clone()).collect();
            names.dedup();
            let names = stored(Arc::new(names));
            let rigs = c.skeletons.iter().map(|s| s.record.name.clone());
            let rigs = stored(Arc::new(rigs.collect::<Vec<_>>()));
            let list = move || names.get();
            fields = fields
                .child(field(
                    tr().transfer.use_material,
                    suggest(
                        tr().transfer.use_material,
                        state.material,
                        tr().transfer.keep_material,
                        list,
                        active,
                    ),
                ))
                .child(field(
                    tr().common.skeleton,
                    suggest(
                        tr().common.skeleton,
                        state.skeleton,
                        tr().transfer.by_bones,
                        move || rigs.get(),
                        active,
                    ),
                ));
        }
        if let Some(parameters) = parameters {
            fields = fields.child(parameters.view(c, active));
        }
        fields
    };

    let build = {
        let base = form.request.clone();
        move || -> Result<Request, String> {
            let text = |s: Signal<String>| untracked(|| s.get()).trim().to_owned();
            let mut request = base.clone();
            if let Some(source) = untracked(|| state.steps.source.get()) {
                request.source = Some(source);
            }
            if !in_place {
                let archive = text(state.archive);
                request.create = fresh || archive == NEW.trim();
                request.archive = if request.create {
                    text(state.package)
                } else {
                    archive
                };
            }
            let bring = untracked(|| state.bring.get());
            if definable && bring != Bring::Assets {
                let pick = &base.pick;
                request.op = Op::Merge;
                request.merge = Some(Merge {
                    items: pick.items.iter().map(usize::to_string).collect(),
                    troops: match bring {
                        Bring::Troops => pick.troop.iter().map(usize::to_string).collect(),
                        _ => vec![],
                    },
                    replace: false,
                    label: Some(label.clone()),
                });
            }
            if let Some(merge) = &mut request.merge {
                merge.replace = untracked(|| state.replace.get());
            }
            match op {
                Op::SaveAs => request.name = Some(text(state.from)),
                Op::Rename | Op::Material | Op::Dds | Op::Obj | Op::Smd => {
                    request.name = Some(text(state.name));
                }
                Op::New => request.warband = Some(untracked(|| state.warband.get())),
                _ => {}
            }
            if op == Op::Obj {
                request.material = Some(text(state.material));
            }
            if op == Op::Smd {
                let filled = |s| Some(text(s)).filter(|v| !v.is_empty());
                request.material = filled(state.material);
                request.skeleton = filled(state.skeleton);
            }
            if let Some(parameters) = parameters {
                parameters.apply(&mut request)?;
            }
            Ok(request)
        }
    };
    if matches!(
        op,
        Op::Undo | Op::Redo | Op::Delete | Op::Model | Op::Acts | Op::Bodies
    ) {
        state.steps.propose(&c, build());
    }
    let shown = c.clone();
    let done = move |c: &Library, request: &Request, plan: &Plan| reveal(model, c, request, plan);
    shell(model, state.steps, shown, fields, build, || true, done)
}

/// 带上哪些定义。改成合并时，资源包换成按来源命名的一个。
fn definitions(
    state: State,
    (gear, troop): (bool, bool),
    merged: String,
    names: Stored<Vec<String>>,
) -> View {
    let words = &tr().transfer;
    let mut options = vec![(Bring::Assets, words.bring_none)];
    if gear {
        options.push((Bring::Items, words.bring_items));
    }
    if troop {
        options.push((Bring::Troops, words.bring_troops));
    }
    let known = names.get().contains(&merged);
    let choose = stored(merged);
    let pick = move |next: Bring| {
        batch(|| {
            state.bring.set(next);
            let merged = choose.get();
            // 用户自己选过资源包时不再改动
            let plain = state.archive.with(|a| a == NEW) && state.package.with(|p| p == IMPORTED);
            if next != Bring::Assets && plain {
                if known {
                    state.archive.set(merged);
                } else {
                    state.package.set(merged);
                }
            }
        });
    };
    nsh_core::prelude::view()
        .gap(px(8.))
        .child(field(
            words.bring,
            segments(
                &options,
                move || state.bring.get(),
                move |next| {
                    untracked(|| pick(next));
                },
            ),
        ))
        .child(when(
            move || state.bring.get() != Bring::Assets,
            move || {
                nsh_core::prelude::view()
                    .gap(px(8.))
                    .child(muted(words.bring_hint))
                    .child(when(
                        move || state.bring.get() == Bring::Troops,
                        move || muted(words.bring_whole),
                    ))
                    .child(replacing(state))
            },
        ))
}

fn replacing(state: State) -> View {
    let words = &tr().transfer;
    nsh_core::prelude::view()
        .gap(px(4.))
        .child(
            action(
                words.replace,
                move || state.replace.get(),
                move || state.replace.update(|v| *v = !*v),
            )
            .self_start(),
        )
        .child(muted(words.replace_hint))
}

/// 上面是填写的内容或核对结果，下面是当前能做的操作。`ready` 为假时还不能核对。
pub fn shell(
    model: Model,
    steps: Steps,
    c: Library,
    fields: impl Fn() -> View + 'static,
    build: impl Fn() -> Result<Request, String> + Clone + 'static,
    ready: impl Fn() -> bool + Copy + 'static,
    done: impl Fn(&Library, &Request, &Plan) + Clone + 'static,
) -> View {
    let row = nsh_core::prelude::view;
    let editing = move || steps.preview.with(Option::is_none);
    let check = {
        let c = c.clone();
        move || steps.propose(&c, build())
    };
    let retry = check.clone();
    row()
        .flex_shrink(1.)
        .child(
            scroller().flex_shrink(1.).child(
                row()
                    .gap(px(10.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(when(editing, fields))
                    .child(dynamic(move || {
                        steps.preview.get().map(|shown| review(&shown.plan))
                    }))
                    .child(when(
                        move || steps.note.with(|n| !n.is_empty()),
                        move || {
                            text(move || steps.note.get())
                                .text_sm()
                                .text_color(move || theme().primary)
                        },
                    )),
            ),
        )
        .child(rule())
        .child(
            row()
                .flex_row()
                .justify_end()
                .gap(px(8.))
                .px(px(14.))
                .py(px(10.))
                .child(when(
                    move || steps.lost.get(),
                    move || {
                        let retry = retry.clone();
                        action(
                            tr().transfer.pick_source,
                            || false,
                            move || {
                                let retry = retry.clone();
                                choose_folder(tr().transfer.pick_source_title, move |path| {
                                    steps.source.set(Some(path));
                                    steps.lost.set(false);
                                    retry();
                                });
                            },
                        )
                    },
                ))
                .child(when(
                    move || !editing() && steps.back,
                    move || {
                        action(
                            tr().transfer.back,
                            || false,
                            move || {
                                if !untracked(|| steps.busy.get()) {
                                    steps.preview.set(None);
                                    steps.note.set(String::new());
                                }
                            },
                        )
                    },
                ))
                .child(when(editing, move || {
                    primary(
                        || tr().common.preview_changes.to_owned(),
                        move || !steps.busy.get() && ready(),
                        check.clone(),
                    )
                }))
                .child(when(
                    move || {
                        let writes = |p: &Arc<Preview>| !p.plan.files.is_empty();
                        steps.preview.with(|p| p.as_ref().is_some_and(writes))
                    },
                    move || {
                        let (c, done) = (c.clone(), done.clone());
                        primary(
                            || tr().transfer.confirm.to_owned(),
                            move || !steps.busy.get(),
                            move || save(model, steps, c.clone(), done.clone()),
                        )
                    },
                )),
        )
}

fn calculate(steps: Steps, c: Library, request: Request) {
    if untracked(|| steps.busy.get()) {
        return;
    }
    steps.busy.set(true);
    steps.note.set(tr().common.checking.into());
    spawn(async move {
        let result = blocking(move || {
            let plan = transfer_current(&c, &request, None)?;
            Ok::<_, anyhow::Error>(Preview { request, plan })
        })
        .await;
        steps.busy.set(false);
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(preview) => {
                steps.note.set(String::new());
                steps.preview.set(Some(Arc::new(preview)));
            }
            Err(e) => {
                steps.lost.set(format!("{e:#}").contains("原来源目录"));
                steps.note.set(explain(&e));
            }
        }
    });
}

fn save(
    model: Model,
    steps: Steps,
    c: Library,
    done: impl FnOnce(&Library, &Request, &Plan) + 'static,
) {
    let Some(preview) = untracked(|| steps.preview.get()) else {
        return;
    };
    if untracked(|| steps.busy.get()) {
        return;
    }
    steps.busy.set(true);
    steps.note.set(tr().transfer.writing.into());
    // 写入开始后不随对话框结束
    model.task(async move {
        let shown = preview.clone();
        let result =
            blocking(move || transfer_current(&c, &shown.request, Some(&shown.plan.token))).await;
        steps.busy.set(false);
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(plan) => {
                model.dialog.set(None);
                let note = (tr().transfer.saved)(plan.files.len());
                model.reload(note, move |c| done(c, &preview.request, &plan));
            }
            Err(e) => {
                steps.preview.set(None);
                steps.note.set(explain(&e));
            }
        }
    });
}

/// 重新扫描后定位到新增或改名的记录。
fn reveal(model: Model, c: &Library, request: &Request, plan: &Plan) {
    if matches!(request.op, Op::Model | Op::Acts | Op::Bodies) {
        // 留在正在看的动作上，核对写入后的样子
        let playing = untracked(|| model.playback.get());
        if playing.actor {
            model.act(playing.action, Some(playing.variant));
        }
        return;
    }
    if request.op == Op::Merge {
        return merge::reveal(model, c, plan);
    }
    for (page, kind) in [
        (Page::Mesh, "mesh"),
        (Page::Material, "material"),
        (Page::Texture, "texture"),
    ] {
        let line = plan.mapping.iter().find(|m| {
            m["kind"] == kind && matches!(m["action"].as_str(), Some("insert" | "rename"))
        });
        let Some(line) = line else { continue };
        let all = Filter {
            scope: Scope::All,
            lod: true,
            ..Filter::default()
        };
        let renamed = line["action"] == "rename";
        let found = all.rows(c, page).into_iter().find(|&id| {
            let source = match page {
                Page::Mesh => Some(c.meshes[id].source),
                Page::Material => c.material(id).map(|m| m.source),
                _ => c.images[id].source,
            };
            let file = source.map(|s| c.summary.archives[s].file.as_str());
            filter::name(c, page, id).as_deref() == line["to"].as_str()
                && (renamed || file == Some(&request.archive))
        });
        if let Some(id) = found {
            model.go(page, Some(id));
            if page == Page::Mesh && request.op == Op::Full {
                model.group();
            }
            return;
        }
    }
}

fn review(plan: &Plan) -> View {
    const SHOWN: usize = 120;
    let row = nsh_core::prelude::view;
    let mut body = row().test_id("review").gap(px(8.)).child(
        text(match plan.files.len() {
            0 => tr().transfer.nothing.to_owned(),
            count => (tr().transfer.changes)(count),
        })
        .font_weight(FontWeight::SEMIBOLD),
    );
    if plan.source != plan.target {
        body = body.child(muted((tr().transfer.source_line)(
            &plan.source.display().to_string(),
        )));
    }
    body = body.child(muted((tr().transfer.target_line)(
        &plan.target.display().to_string(),
    )));
    let defined = |m: &&serde_json::Value| matches!(m["kind"].as_str(), Some("item" | "troop"));
    let defines = plan.mapping.iter().any(|m| defined(&m));
    if !plan.items.is_empty() && !defines {
        let count = plan.items.len();
        body = body.child(muted((tr().transfer.items_line)(count)));
    }
    let mut files = row()
        .gap(px(3.))
        .p(px(10.))
        .rounded(move || theme().radius)
        .bg(move || theme().background);
    for f in plan.files.iter().take(SHOWN) {
        let mark = match (&f.before, &f.after) {
            (None, _) => "＋",
            (_, None) => "−",
            _ => "↻",
        };
        let from = if f.source {
            tr().transfer.source_mark
        } else {
            ""
        };
        files = files.child(text(format!("{from}{mark} {}", f.path)).text_xs());
    }
    if plan.files.len() > SHOWN {
        files = files.child(muted((tr().transfer.more_files)(plan.files.len() - SHOWN)));
    }
    if !plan.files.is_empty() {
        body = body.child(files);
    }
    for warning in &plan.warnings {
        body = body.child(
            text(say(warning))
                .text_sm()
                .text_color(move || theme().primary),
        );
    }
    if !plan.mapping.is_empty() {
        body = body.child(muted((tr().transfer.mapping)(plan.mapping.len())));
        let word = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        // 定义只有几条，排在大量模型和贴图前面
        let rest = plan.mapping.iter().filter(|m| !defined(m));
        let rows = plan.mapping.iter().filter(defined).chain(rest);
        let called = |id: &str| {
            let item = plan.items.iter().find(|i| i["id"] == id)?;
            item["name"].as_str().map(str::to_owned)
        };
        for m in rows.take(SHOWN) {
            let kind = match m["kind"].as_str() {
                Some("mesh") => tr().transfer.kind_mesh,
                Some("material") => tr().transfer.kind_material,
                Some("texture") => tr().transfer.kind_texture,
                Some("shader") => tr().transfer.kind_shader,
                Some("animation") => tr().transfer.kind_animation,
                Some("action") => tr().transfer.kind_action,
                Some("skeleton") => tr().transfer.kind_skeleton,
                Some("race") => tr().transfer.kind_race,
                Some("item") => tr().transfer.kind_item,
                Some("bodies") => tr().transfer.kind_bodies,
                Some("troop") => tr().transfer.kind_troop,
                Some("body") => tr().transfer.kind_body,
                Some("prop") => tr().transfer.kind_prop,
                _ => tr().transfer.kind_other,
            };
            let verb = match m["action"].as_str() {
                Some("reuse") => tr().transfer.verb_reuse,
                Some("insert") => tr().transfer.verb_insert,
                Some("cut") => tr().transfer.verb_cut,
                Some("delete") => tr().transfer.verb_delete,
                Some("reference") => tr().transfer.verb_reference,
                Some("update") => tr().transfer.verb_update,
                Some("rename") => tr().transfer.verb_rename,
                _ => tr().transfer.verb_other,
            };
            let (from, to) = (word(&m["from"]), word(&m["to"]));
            let names = match (from.is_empty(), to.is_empty()) {
                (false, false) if from != to => format!("{from} → {to}"),
                (_, false) => to,
                _ => from.clone(),
            };
            let names = match called(&from) {
                Some(name) => format!("{name}　{names}"),
                None => names,
            };
            body = body.child(
                row()
                    .flex_row()
                    .gap(px(10.))
                    .child(muted(format!("{kind} · {verb}")).w(px(tr().common.kind_width)))
                    .child(text(names).text_xs().flex_1()),
            );
        }
        if plan.mapping.len() > SHOWN {
            body = body.child(muted((tr().transfer.more_rows)(plan.mapping.len() - SHOWN)));
        }
    }
    body
}
