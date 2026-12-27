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
    model::{Library, Model},
    widgets::{action, choice, entry, field, muted, primary, rule, suggest},
};
use crate::{
    Material,
    transfer::{Op, Plan, Request, transfer_current},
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
}

/// 打开表单，`archive` 是预先选中的目标资源包。
pub fn open(model: Model, request: Request, archive: Option<String>) {
    let form = Form { request, archive };
    model.dialog.set(Some(Dialog::Form(Box::new(form))));
}

impl Form {
    pub fn title(&self) -> String {
        match self.request.op {
            Op::New => "新建 BRF",
            Op::SaveAs => "另存 BRF",
            Op::Copy => "粘贴到资源包",
            Op::Full => "完整粘贴到资源包",
            Op::Cut => "剪切到资源包",
            Op::Action => "粘贴动作",
            Op::Duplicate => "创建副本",
            Op::Rename => "重命名",
            Op::Delete => "删除记录",
            Op::Material => "新建材质",
            Op::Update => "编辑材质参数",
            Op::Dds => "导入 DDS",
            Op::Obj => "导入静态 OBJ",
            Op::Smd => "导入 SMD",
            Op::Model => "导入模型",
            Op::Acts => "修改动作",
            Op::Bodies => "修改受击范围",
            Op::Undo => "撤销资源操作",
            Op::Redo => "重做资源操作",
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
const SLOTS: [&str; 5] = ["底色 A", "底色 B", "法线", "环境", "高光"];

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
        request.flags = Some(parsed.map_err(|_| "标志位需要十六进制或十进制整数")?);
        let specular: Vec<f32> = text(self.specular)
            .split([' ', ',', '\t'])
            .filter(|v| !v.is_empty())
            .map(|v| v.parse::<f32>().ok().filter(|v| v.is_finite()))
            .collect::<Option<_>>()
            .ok_or("高光参数需要四个数值")?;
        request.specular = Some(specular.try_into().map_err(|_| "高光参数需要四个数值")?);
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
                "着色器",
                suggest("着色器", self.shader, "", move || shaders.get(), active),
            ))
            .child(field("标志位", entry("标志位", self.flags, "0x0")));
        for (label, map) in SLOTS.into_iter().zip(self.maps) {
            form = form.child(field(
                label,
                suggest(label, map, "none", move || textures.get(), active),
            ));
        }
        form.child(field(
            "光泽度 / RGB",
            entry("光泽度 / RGB", self.specular, "0  0  0  0"),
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
    note: Signal<String>,
    busy: Signal<bool>,
    /// 跨 MOD 剪切的历史需要用户指出原来源。
    source: Signal<Option<PathBuf>>,
    lost: Signal<bool>,
    preview: Signal<Option<Arc<Preview>>>,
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
    let state = State {
        archive: signal(preferred.clone().unwrap_or(NEW.into())),
        package: signal("studio_import.brf".to_owned()),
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
        note: signal(String::new()),
        busy,
        source: signal(None),
        lost: signal(false),
        preview: signal(None),
    };
    let parameters = matches!(op, Op::Material | Op::Update)
        .then(|| Parameters::new(old.filter(|_| op == Op::Update)));
    let active = signal(None);
    let in_place = matches!(
        op,
        Op::Delete | Op::Rename | Op::Update | Op::Undo | Op::Redo
    );
    let fresh = matches!(op, Op::New | Op::SaveAs);

    let picked = form.request.pick.meshes.len();
    let (source, file) = (form.request.source.clone(), form.request.file.clone());
    let library = c.clone();
    let names = stored(packages);
    // 填写的内容保存在 state 里，返回修改时重新摆出
    let fields = move || {
        let c = &library;
        let mut fields = nsh_core::prelude::view().gap(px(8.));
        if let Some(source) = &source {
            fields = fields.child(muted(format!("来自 {}", source.display())));
        }
        if let Some(file) = &file {
            fields = fields.child(muted(file.display().to_string()));
        }
        if matches!(op, Op::Delete | Op::Rename) {
            let name = selected.clone().unwrap_or_default();
            let what = if picked > 1 {
                format!("{name} 等 {picked} 条记录")
            } else {
                name
            };
            fields = fields.child(muted(format!(
                "{what}　仅修改资源，物品和兵种定义保持原样。"
            )));
        }
        if op == Op::Action {
            fields = fields.child(muted(
                "动作写入 actions.txt，目标缺少的动画写入下面的资源包。".to_owned(),
            ));
        }
        if op == Op::Cut {
            fields = fields.child(muted(
                "确认后移除源包内的选中记录。共享依赖与磁盘 DDS 保留。".to_owned(),
            ));
        }
        if op == Op::Update {
            fields = fields.child(
                text(selected.clone().unwrap_or_default()).font_weight(FontWeight::SEMIBOLD),
            );
        }
        if !in_place {
            if !fresh {
                fields = fields.child(field(
                    "目标资源包",
                    choice(
                        "目标资源包",
                        move || {
                            std::iter::once(SelectItem::new(NEW, "＋ 新建 BRF"))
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
                            "新包名",
                            entry("新包名", state.package, "studio_import.brf"),
                        ))
                        .child(muted(
                            if op == Op::SaveAs {
                                "另存到 Resource 目录，保留现有加载顺序。"
                            } else {
                                "新包保存到 Resource 并注册到 module.ini。"
                            }
                            .to_owned(),
                        ))
                },
            ));
            if op == Op::SaveAs {
                fields = fields.child(field(
                    "另存来源",
                    choice(
                        "另存来源",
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
            fields = fields.child(field("名称", entry("名称", state.name, "资源名称")));
        }
        if op == Op::New {
            fields = fields.child(field(
                "格式",
                choice(
                    "格式",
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
                    "使用材质",
                    suggest("使用材质", state.material, "", move || names.get(), active),
                ))
                .child(muted("单材质静态 OBJ，使用三角面或四边面。".to_owned()));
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
                    "使用材质",
                    suggest("使用材质", state.material, "沿用文件中的名称", list, active),
                ))
                .child(field(
                    "骨架",
                    suggest(
                        "骨架",
                        state.skeleton,
                        "按骨骼名称判断",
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
            if let Some(source) = untracked(|| state.source.get()) {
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
    let plan = {
        let c = c.clone();
        move || match build() {
            Ok(request) => calculate(state, c.clone(), request),
            Err(e) => state.note.set(e),
        }
    };
    if matches!(op, Op::Undo | Op::Redo | Op::Delete) {
        plan();
    }
    let retry = plan.clone();
    let editing = move || state.preview.with(Option::is_none);
    row()
        .flex_shrink(1.)
        .child(
            scroll().flex_shrink(1.).child(
                row()
                    .gap(px(10.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(when(editing, fields))
                    .child(dynamic(move || {
                        state.preview.get().map(|shown| review(&shown.plan))
                    }))
                    .child(when(
                        move || state.note.with(|n| !n.is_empty()),
                        move || {
                            text(move || state.note.get())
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
                    move || state.lost.get(),
                    move || {
                        let retry = retry.clone();
                        action(
                            "选择剪切的来源 MOD…".to_owned(),
                            || false,
                            move || {
                                let retry = retry.clone();
                                choose_folder("选择剪切的来源 MOD 目录", move |path| {
                                    state.source.set(Some(path));
                                    state.lost.set(false);
                                    retry();
                                });
                            },
                        )
                    },
                ))
                .child(when(
                    move || {
                        !editing() && !in_place
                            || !editing() && matches!(op, Op::Rename | Op::Update)
                    },
                    move || {
                        action(
                            "返回修改".to_owned(),
                            || false,
                            move || {
                                if !untracked(|| state.busy.get()) {
                                    state.preview.set(None);
                                    state.note.set(String::new());
                                }
                            },
                        )
                    },
                ))
                .child(when(editing, move || {
                    let plan = plan.clone();
                    primary(|| "预览变更".to_owned(), move || !state.busy.get(), plan)
                }))
                .child(when(
                    move || {
                        state
                            .preview
                            .with(|p| p.as_ref().is_some_and(|p| !p.plan.files.is_empty()))
                    },
                    move || {
                        let c = c.clone();
                        primary(
                            || "确认并保存".to_owned(),
                            move || !state.busy.get(),
                            move || save(model, state, c.clone()),
                        )
                    },
                )),
        )
}

fn calculate(state: State, c: Library, request: Request) {
    if untracked(|| state.busy.get()) {
        return;
    }
    state.busy.set(true);
    state.note.set("正在检查资源与文件…".into());
    spawn(async move {
        let result = blocking(move || {
            let plan = transfer_current(&c, &request, None)?;
            Ok::<_, anyhow::Error>(Preview { request, plan })
        })
        .await;
        state.busy.set(false);
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(preview) => {
                state.note.set(String::new());
                state.preview.set(Some(Arc::new(preview)));
            }
            Err(e) => {
                let message = format!("{e:#}");
                state.lost.set(message.contains("原来源目录"));
                state.note.set(message);
            }
        }
    });
}

fn save(model: Model, state: State, c: Library) {
    let Some(preview) = untracked(|| state.preview.get()) else {
        return;
    };
    if untracked(|| state.busy.get()) {
        return;
    }
    state.busy.set(true);
    state.note.set("正在写入并校验…".into());
    // 写入开始后不随对话框结束
    model.task(async move {
        let shown = preview.clone();
        let result =
            blocking(move || transfer_current(&c, &shown.request, Some(&shown.plan.token))).await;
        state.busy.set(false);
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(done) => {
                model.dialog.set(None);
                let note = format!("已保存 {} 个文件　·　可在编辑菜单中撤销", done.files.len());
                model.reload(note, move |c| reveal(model, c, &preview.request, &done));
            }
            Err(e) => {
                state.preview.set(None);
                state.note.set(format!("{e:#}"));
            }
        }
    });
}

/// 重新扫描后定位到新增或改名的记录。
fn reveal(model: Model, c: &Library, request: &Request, plan: &Plan) {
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
            0 => "无需写入，目标已具备这些资源".to_owned(),
            count => format!("将变更 {count} 个文件"),
        })
        .font_weight(FontWeight::SEMIBOLD),
    );
    if plan.source != plan.target {
        body = body.child(muted(format!("来源　{}", plan.source.display())));
    }
    body = body.child(muted(format!("目标　{}", plan.target.display())));
    if !plan.items.is_empty() {
        let count = plan.items.len();
        body = body.child(muted(format!("{count} 项装备资源 · 保留物品和兵种定义")));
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
        let from = if f.source { "来源　" } else { "" };
        files = files.child(text(format!("{from}{mark} {}", f.path)).text_xs());
    }
    if plan.files.len() > SHOWN {
        files = files.child(muted(format!("另有 {} 个文件", plan.files.len() - SHOWN)));
    }
    if !plan.files.is_empty() {
        body = body.child(files);
    }
    for warning in &plan.warnings {
        body = body.child(
            text(warning.clone())
                .text_sm()
                .text_color(move || theme().primary),
        );
    }
    if !plan.mapping.is_empty() {
        body = body.child(muted(format!("资源映射 · {}", plan.mapping.len())));
        let word = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_owned();
        for m in plan.mapping.iter().take(SHOWN) {
            let kind = match m["kind"].as_str() {
                Some("mesh") => "模型",
                Some("material") => "材质",
                Some("texture") => "贴图",
                Some("shader") => "着色器",
                Some("animation") => "动画",
                Some("action") => "动作",
                _ => "资源",
            };
            let verb = match m["action"].as_str() {
                Some("reuse") => "复用",
                Some("insert") => "新增",
                Some("cut") => "移出",
                Some("delete") => "删除",
                Some("reference") => "引用",
                Some("update") => "修改",
                Some("rename") => "改名",
                _ => "处理",
            };
            let (from, to) = (word(&m["from"]), word(&m["to"]));
            let names = match (from.is_empty(), to.is_empty()) {
                (false, false) if from != to => format!("{from} → {to}"),
                (_, false) => to,
                _ => from,
            };
            body = body.child(
                row()
                    .flex_row()
                    .gap(px(10.))
                    .child(muted(format!("{kind} · {verb}")).w(px(86.)))
                    .child(text(names).text_xs().flex_1()),
            );
        }
        if plan.mapping.len() > SHOWN {
            body = body.child(muted(format!("另有 {} 项", plan.mapping.len() - SHOWN)));
        }
    }
    body
}
