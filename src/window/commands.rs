/*
 * [INPUT]: 当前页面、选择和编辑状态
 * [OUTPUT]: 右键菜单、系统菜单栏、预览快捷键和共用命令
 * [POS]: 所有入口共用的一份命令表
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    agent, checks, creature,
    dialogs::Dialog,
    editor, export,
    filter::Page,
    kit, merge,
    model::{Library, Model},
    motions,
    transfer::open,
    words::{Language, explain, tr},
};
use crate::transfer::{Clipboard, Op, Pick, Request};
use nsh_core::{
    access::file_url_path,
    desktop::MenuRole,
    element::desktop::{MenuItem, set_application_menu},
    file_dialog::FileFilter,
    prelude::*,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Copy,
    CopyAll,
    Cut,
    Paste,
    Duplicate,
    Rename,
    Delete,
    EditMesh,
    EditMaterial,
    Kit,
    Motions,
    MakePack,
    InstallPack,
    New,
    SaveAs,
    NewMaterial,
    ImportDds,
    ImportObj,
    ImportSmd,
    ImportModel,
    ReplaceModel,
    ExportSmd,
    ExportMotion,
    Undo,
    Redo,
    Open,
    OpenAnother,
    CloneModule,
    Relink,
    Reload,
    Export,
    Check,
    Agent,
}
use Command::*;

impl Command {
    pub fn title(self) -> &'static str {
        match self {
            Copy => tr().command.copy,
            CopyAll => tr().command.copy_all,
            Cut => tr().command.cut,
            Paste => tr().command.paste,
            Duplicate => tr().command.duplicate,
            Rename => tr().command.rename,
            Delete => tr().command.delete,
            EditMesh => tr().command.edit_mesh,
            EditMaterial => tr().command.edit_material,
            Kit => tr().command.kit,
            Motions => tr().command.motions,
            MakePack => tr().merge.make,
            InstallPack => tr().merge.install,
            New => tr().command.new,
            SaveAs => tr().command.save_as,
            NewMaterial => tr().command.new_material,
            ImportDds => tr().command.import_dds,
            ImportObj => tr().command.import_obj,
            ImportSmd => tr().command.import_smd,
            ImportModel => tr().creature.open,
            ReplaceModel => tr().creature.reopen,
            ExportSmd => tr().command.export_smd,
            ExportMotion => tr().command.export_motion,
            Undo => tr().command.undo,
            Redo => tr().command.redo,
            Open => tr().command.open,
            OpenAnother => tr().command.open_another,
            CloneModule => tr().merge.clone,
            Relink => tr().command.relink,
            Reload => tr().command.reload,
            Export => tr().command.export,
            Check => tr().command.check,
            Agent => tr().command.agent,
        }
    }

    fn shortcut(self) -> Option<&'static str> {
        Some(match self {
            Copy => "mod+c",
            CopyAll => "mod+shift+c",
            Cut => "mod+x",
            Paste => "mod+v",
            Duplicate => "mod+d",
            Undo => "mod+z",
            Redo => "mod+shift+z",
            Open => "mod+o",
            OpenAnother => "mod+shift+o",
            Reload => "mod+r",
            Export => "mod+e",
            _ => return None,
        })
    }

    /// 文本框也使用这些键，菜单栏抢先处理会使复制和粘贴文字失效。
    fn edits_text(self) -> bool {
        matches!(self, Copy | Cut | Paste | Undo | Redo)
    }
}

/// 选中的记录，以及能写入它的资源包。
pub struct Target {
    pub pick: Pick,
    pub archive: Option<String>,
}

fn target(c: &Library, page: Page, ids: &[usize], current: usize) -> Target {
    let source = match page {
        Page::Mesh => Some(c.meshes[current].source),
        Page::Material => c.material(current).map(|m| m.source),
        Page::Texture => c.images[current].source,
        Page::Item | Page::Troop => None,
    };
    let archive = source.map(|s| &c.summary.archives[s]);
    let mut pick = Pick::default();
    match page {
        Page::Mesh => pick.meshes = ids.to_vec(),
        Page::Material => pick.materials = vec![current],
        Page::Texture => pick.textures = vec![current],
        Page::Item => pick.items = vec![current],
        Page::Troop => pick.troop = Some(current),
    }
    Target {
        pick,
        archive: archive.filter(|a| a.editable).map(|a| a.file.clone()),
    }
}

impl Model {
    pub fn target(self) -> Option<Target> {
        let c = self.current()?;
        let (page, chosen) = untracked(|| (self.page.get(), self.selection.get()));
        Some(target(&c, page, &chosen.ids, chosen.current?))
    }

    /// 能对当前选择执行的操作，按菜单分组。
    fn choices(self) -> [Vec<Command>; 4] {
        let (page, count) = untracked(|| (self.page.get(), self.selection.with(|s| s.ids.len())));
        let editable = self.target().map(|t| t.archive.is_some());
        let mut own = match (page, editable) {
            (_, None) => vec![],
            (Page::Troop, _) => vec![Kit, Motions, MakePack, ExportMotion],
            (Page::Item, _) => vec![CopyAll, Motions, MakePack, ExportMotion],
            (_, Some(false)) => vec![Copy, CopyAll, Duplicate],
            (_, Some(true)) => {
                let mut list = vec![Copy, CopyAll, Cut, Duplicate];
                if count == 1 {
                    list.push(Rename);
                }
                list.push(Delete);
                if page == Page::Material {
                    list.push(EditMaterial);
                }
                list
            }
        };
        if page == Page::Mesh && !own.is_empty() {
            if self.current().is_some_and(|c| editor::available(self, &c)) {
                own.push(EditMesh);
            }
            own.push(ExportSmd);
            if self
                .current()
                .is_some_and(|c| creature::current(self, &c).is_some())
            {
                own.push(ReplaceModel);
            }
        }
        [
            own,
            vec![Paste, InstallPack],
            vec![
                New,
                SaveAs,
                NewMaterial,
                ImportDds,
                ImportObj,
                ImportSmd,
                ImportModel,
            ],
            vec![Undo, Redo, OpenAnother, CloneModule, Agent],
        ]
    }

    pub fn menu(self) -> Vec<MenuItem> {
        let mut items = vec![];
        for group in self.choices() {
            if !items.is_empty() && !group.is_empty() {
                items.push(MenuItem::separator());
            }
            for command in group {
                let item = MenuItem::new(command.title()).on_select(move || self.run(command));
                items.push(match command.shortcut() {
                    Some(keys) => item.shortcut(keys),
                    None => item,
                });
            }
        }
        items
    }

    /// 界面语言的选项。
    pub fn languages(self) -> Vec<MenuItem> {
        let now = untracked(|| self.language.get());
        let item = |language: Language| {
            MenuItem::new(language.name())
                .checked(language == now)
                .on_select(move || self.speak(language))
        };
        Language::ALL.map(item).into()
    }

    fn available(self, command: Command) -> bool {
        let ready = self.current().is_some() && !untracked(|| self.opening.get());
        match command {
            Open => !untracked(|| self.opening.get()),
            OpenAnother => true,
            Relink | Reload | Export | Check | Agent => ready,
            _ => ready && self.choices().iter().flatten().any(|&c| c == command),
        }
    }

    pub fn run(self, command: Command) {
        if untracked(|| self.dialog.with(Option::is_some)) || !self.available(command) {
            return;
        }
        match command {
            Copy => self.copy(Op::Copy, None),
            CopyAll => self.copy(Op::Full, None),
            Cut => self.copy(Op::Cut, None),
            Paste => self.paste(),
            Duplicate | Rename | Delete | EditMaterial => {
                let Some(target) = self.target() else { return };
                let op = match command {
                    Duplicate => Op::Duplicate,
                    Rename => Op::Rename,
                    Delete => Op::Delete,
                    _ => Op::Update,
                };
                let request = Request {
                    pick: target.pick,
                    ..Request::new(op)
                };
                open(self, request, target.archive);
            }
            EditMesh => batch(|| {
                self.focus_mode.set(false);
                self.details.set(true);
                self.rigged.set(false);
                self.editing.set(true);
            }),
            Kit => kit::open(self),
            MakePack => merge::make(self),
            InstallPack => merge::pick(self),
            CloneModule => merge::clone(self),
            Motions => motions::open(self),
            New => open(self, Request::new(Op::New), None),
            SaveAs | NewMaterial => {
                let op = if command == SaveAs {
                    Op::SaveAs
                } else {
                    Op::Material
                };
                let archive = self.target().and_then(|t| t.archive);
                open(self, Request::new(op), archive);
            }
            ImportDds => self.import(Op::Dds, "dds"),
            ImportObj => self.import(Op::Obj, "obj"),
            ImportSmd => self.import(Op::Smd, "smd"),
            ImportModel => creature::pick(self),
            ReplaceModel => creature::reopen(self),
            ExportSmd => export::meshes(self),
            ExportMotion => export::motion(self),
            Undo => open(self, Request::new(Op::Undo), None),
            Redo => open(self, Request::new(Op::Redo), None),
            Open => choose_folder(tr().command.pick_module, move |path| {
                self.open(path, None, None);
            }),
            OpenAnother => choose_folder(tr().command.pick_another, move |path| {
                if let Err(e) = open_window(&path) {
                    self.dialog
                        .set(Some(Dialog::notice(tr().command.cannot_open, explain(&e))));
                }
            }),
            Relink => choose_folder(tr().command.pick_game, move |path| {
                self.relink(path);
            }),
            Reload => self.reload("", |_| {}),
            Export => export::export(self),
            Check => checks::open(self),
            Agent => agent::copy(self),
        }
    }

    /// 把选集交给剪贴板，任何 OpenBRF Studio 窗口都能粘贴。
    pub fn copy(self, op: Op, pick: Option<Pick>) {
        let Some(c) = self.current() else { return };
        let Some(pick) = pick.or_else(|| self.target().map(|t| t.pick)) else {
            return;
        };
        self.task(async move {
            let result =
                blocking(move || clipboard().and_then(|board| board.copy(&c, op, pick))).await;
            match result.map_err(anyhow::Error::from).flatten() {
                Ok(()) => self.status.set(
                    match op {
                        Op::Cut => tr().command.copied_cut,
                        Op::Action => tr().command.copied_actions,
                        Op::Full => tr().command.copied_all,
                        _ => tr().command.copied,
                    }
                    .to_owned(),
                ),
                Err(e) => self
                    .dialog
                    .set(Some(Dialog::notice(tr().command.cannot_copy, explain(&e)))),
            }
        });
    }

    fn paste(self) {
        let Some(c) = self.current() else { return };
        match clipboard().and_then(|board| board.paste()) {
            Ok(request) => {
                let here = request.source.as_deref() == Some(c.directories().0);
                // 来自其他 MOD 的资源默认放进新包
                let archive = self.target().and_then(|t| t.archive).filter(|_| here);
                open(self, request, archive);
            }
            Err(e) => self
                .dialog
                .set(Some(Dialog::notice(tr().command.cannot_paste, explain(&e)))),
        }
    }

    fn import(self, op: Op, extension: &'static str) {
        let archive = self.target().and_then(|t| t.archive);
        let picker = file_dialog()
            .title((tr().command.pick_file)(&extension.to_uppercase()))
            .filter(FileFilter::new(extension.to_uppercase(), [extension]));
        let answer = picker.open_file();
        self.task(async move {
            if let Ok(Some(file)) = answer.await {
                let request = Request {
                    file: Some(file),
                    ..Request::new(op)
                };
                open(self, request, archive);
            }
        });
    }
}

/// 拖进窗口的目录当作 MOD 打开，文件按类型导入。
pub fn accept(model: Model, dropped: &FileDropEvent) {
    let first = dropped.uris.first();
    let Some(path) = first.and_then(|uri| file_url_path(uri)) else {
        return;
    };
    if untracked(|| model.dialog.with(Option::is_some)) {
        return;
    }
    if path.is_dir() {
        // 内容包装进当前的 MOD，其余目录当作 MOD 打开
        return if path.join("pack.json").is_file() && model.current().is_some() {
            merge::install(model, path);
        } else {
            model.open(path, None, None);
        };
    }
    let kind = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let kind = kind.to_ascii_lowercase();
    if model.current().is_none() {
        return;
    }
    let op = match kind.as_str() {
        "dds" => Op::Dds,
        "obj" => Op::Obj,
        // 没有指明新骨架时，SMD 对应到已有的骨架
        "smd" => Op::Smd,
        _ if creature::KINDS.contains(&kind.as_str()) => return creature::open(model, path),
        _ => return,
    };
    let request = Request {
        file: Some(path),
        ..Request::new(op)
    };
    open(model, request, model.target().and_then(|t| t.archive));
}

/// 测试用环境变量换掉本机共用的剪贴板，避免读写用户正在使用的内容。
fn clipboard() -> anyhow::Result<Clipboard> {
    match std::env::var_os("OPENBRF_STUDIO_CLIPBOARD") {
        Some(path) => Ok(Clipboard::at(path.into())),
        None => Clipboard::shared(),
    }
}

/// 每个 MOD 使用自己的进程，读取和写入互不影响。
fn open_window(module: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(module.join("module.ini").is_file(), tr().command.no_ini);
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .arg("--module")
        .arg(module)
        .spawn()?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

pub fn choose_folder(title: &'static str, chosen: impl FnOnce(PathBuf) + 'static) {
    let answer = file_dialog().title(title).open_folder();
    spawn(async move {
        match answer.await {
            Ok(Some(path)) => chosen(path),
            Ok(None) => {}
            Err(e) => log::warn!("无法打开目录选择窗口 {e}"),
        }
    });
}

/// 注册快捷键。在文本框里输入时，编辑键留给文本框。
pub fn bind(model: Model) {
    let page = move || untracked(|| model.page.get());
    let quiet = move || untracked(|| model.dialog.with(Option::is_none) && !model.editing.get());
    for command in [
        Copy,
        CopyAll,
        Cut,
        Paste,
        Duplicate,
        Undo,
        Redo,
        Open,
        OpenAnother,
        Reload,
        Export,
    ] {
        if let Some(keys) = command.shortcut() {
            on_key(keys, move |_| model.run(command));
        }
    }
    let list = |keys: &'static str, by: isize, extend: bool| {
        on_key(keys, move |_| {
            if quiet() {
                model.step(by, extend);
            }
        });
    };
    list("up", -1, false);
    list("down", 1, false);
    list("shift+up", -1, true);
    list("shift+down", 1, true);
    on_key("g", move |_| {
        if quiet() && page() == Page::Mesh {
            model.group();
        }
    });
    on_key("i", move |_| {
        if quiet() {
            model.toggle_details();
        }
    });
    on_key("b", move |_| {
        if quiet() && !matches!(page(), Page::Material | Page::Texture) {
            model.toggle_bones();
        }
    });
    on_key("v", move |_| {
        if quiet() {
            model.toggle_focus();
        }
    });
    on_key("escape", move |_| {
        if quiet() && untracked(|| model.focus_mode.get()) {
            model.toggle_focus();
        } else if quiet() && page() == Page::Mesh {
            model.isolate();
        }
    });
    on_key("f", move |_| {
        if quiet() {
            model.frame(untracked(|| model.angle.get()));
        }
    });
    on_key("space", move |_| {
        if quiet() && untracked(|| model.playback.with(|p| p.seconds > 0.)) {
            model.play(!untracked(|| model.playing.get()));
        }
    });
}

/// macOS 的系统菜单栏。其他平台的入口都在窗口内。
pub fn menu_bar(model: Model) {
    if !cfg!(target_os = "macos") {
        return;
    }
    // 换语言后重新生成
    model.language.get();
    let item = move |command: Command| {
        let item = MenuItem::new(command.title()).on_select(move || model.run(command));
        match command.shortcut().filter(|_| !command.edits_text()) {
            Some(keys) => item.shortcut(keys),
            None => item,
        }
    };
    set_application_menu(vec![
        MenuItem::submenu(
            "OpenBRF Studio",
            [
                MenuItem::role(MenuRole::About),
                MenuItem::separator(),
                MenuItem::role(MenuRole::Hide),
                MenuItem::role(MenuRole::Quit),
            ],
        ),
        MenuItem::submenu(
            tr().command.file_menu,
            [
                item(Open),
                item(OpenAnother),
                item(CloneModule),
                item(Relink),
                item(Reload),
                MenuItem::separator(),
                item(Export),
                item(Check),
                item(Agent),
                MenuItem::separator(),
                MenuItem::submenu(tr().viewer.language, model.languages()),
            ],
        ),
        MenuItem::submenu(
            tr().command.edit_menu,
            [
                MenuItem::role(MenuRole::Undo),
                MenuItem::role(MenuRole::Redo),
                MenuItem::separator(),
                MenuItem::role(MenuRole::Cut),
                MenuItem::role(MenuRole::Copy),
                MenuItem::role(MenuRole::Paste),
                MenuItem::role(MenuRole::SelectAll),
            ],
        ),
        MenuItem::submenu(
            tr().command.asset_menu,
            [
                item(Copy),
                item(CopyAll),
                item(Cut),
                item(Paste),
                item(Duplicate),
                item(Rename),
                item(Delete),
                item(EditMesh),
                item(EditMaterial),
                item(Kit),
                item(Motions),
                item(MakePack),
                item(InstallPack),
                MenuItem::separator(),
                item(New),
                item(SaveAs),
                item(NewMaterial),
                item(ImportDds),
                item(ImportObj),
                item(ImportSmd),
                item(ImportModel),
                item(ReplaceModel),
                item(ExportSmd),
                item(ExportMotion),
                MenuItem::separator(),
                item(Undo),
                item(Redo),
            ],
        ),
        MenuItem::submenu(
            tr().command.window_menu,
            [
                MenuItem::role(MenuRole::Minimize),
                MenuItem::role(MenuRole::Zoom),
                MenuItem::role(MenuRole::Close),
            ],
        ),
    ]);
}
