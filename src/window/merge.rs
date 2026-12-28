/*
 * [INPUT]: 选中的物品或兵种、带 pack.json 的文件夹、正在使用的 MOD
 * [OUTPUT]: 新的内容包文件夹、安装内容包的合并请求、MOD 的副本
 * [POS]: 内容包和 MOD 副本。把定义合并进来的选项在粘贴和安装的表单里
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    commands::choose_folder,
    dialogs::Dialog,
    filter::Page,
    model::{Library, Model},
    transfer,
    widgets::{entry, field, muted, primary, rule, scroller},
    words::{explain, say, tr},
};
use crate::transfer::{Merge, Op, Pack, Request, new_module};
use nsh_base::theme;
use nsh_core::prelude::*;
use std::path::{Path, PathBuf};

/// 要写成内容包的物品或兵种。
#[derive(Clone, PartialEq)]
pub struct Draft {
    name: String,
    about: String,
    items: Vec<String>,
    troops: Vec<String>,
}

/// 选择内容包的文件夹。
pub fn pick(model: Model) {
    choose_folder(tr().merge.pick_pack, move |folder| install(model, folder));
}

/// 打开安装表单，列出内容包的全部内容。
pub fn install(model: Model, folder: PathBuf) {
    let Some(c) = model.current() else { return };
    let pack = match Pack::read(&folder) {
        Ok(Some(pack)) => pack,
        other => {
            let missing = tr().merge.not_pack.to_owned();
            let reason = other.err().map_or(missing, |e| explain(&e));
            let notice = Dialog::notice(tr().merge.cannot_install, reason);
            return model.dialog.set(Some(notice));
        }
    };
    let about = [&pack.name, &pack.version, &pack.author, &pack.license];
    let about = about.into_iter().filter(|t| !t.is_empty()).cloned();
    let about = about.collect::<Vec<_>>().join("　·　");
    let contents = (tr().merge.contents)(pack.items.len(), pack.troops.len());
    let archive = Merge::archive(&pack.name);
    let known = c.summary.archives.iter();
    let known = known.clone().any(|a| a.editable && a.file == archive);
    let request = Request {
        archive: archive.clone(),
        source: Some(folder),
        merge: Some(Merge {
            items: pack.items,
            troops: pack.troops,
            replace: false,
            label: Some(pack.name),
        }),
        ..Request::new(Op::Merge)
    };
    transfer::explained(
        model,
        request,
        known.then_some(archive),
        format!("{about}\n{contents}"),
    );
}

/// 当前的装备，或兵种连同他的全部库存。
pub fn make(model: Model) {
    let Some(c) = model.current() else { return };
    let (page, id) = untracked(|| (model.page.get(), model.selection.with(|s| s.current)));
    let draft = match (page, id) {
        (Page::Item, Some(id)) => {
            let item = &c.roster.items[id];
            Draft {
                name: item.name.clone(),
                about: item.name.clone(),
                items: vec![item.id.clone()],
                troops: vec![],
            }
        }
        (Page::Troop, Some(id)) => {
            let troop = &c.roster.troops[id];
            Draft {
                name: troop.name.clone(),
                about: (tr().merge.troop)(&troop.name, troop.inventory.len()),
                items: vec![],
                troops: vec![troop.id.clone()],
            }
        }
        _ => return,
    };
    model.dialog.set(Some(Dialog::Pack(draft)));
}

/// 名称里不能用在文件夹上的字符换成横线。
fn folder_name(name: &str) -> String {
    let plain = |c: char| {
        if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
            '-'
        } else {
            c
        }
    };
    name.trim().chars().map(plain).collect()
}

pub fn view(model: Model, draft: Draft, busy: Signal<bool>) -> View {
    let row = nsh_core::prelude::view;
    let Some(c) = model.current() else {
        return row();
    };
    let words = &tr().merge;
    let name = signal(draft.name.clone());
    let version = signal("1.0".to_owned());
    let author = signal(String::new());
    let license = signal(String::new());
    let note = signal(String::new());
    let write = move || {
        let text = |s: Signal<String>| untracked(|| s.get()).trim().to_owned();
        let pack = Pack {
            format: 1,
            name: text(name),
            version: text(version),
            author: text(author),
            license: text(license),
            items: draft.items.clone(),
            troops: draft.troops.clone(),
        };
        let c = c.clone();
        let answer = file_dialog()
            .title(words.place)
            .file_name(folder_name(&pack.name))
            .save_file();
        model.task(async move {
            let Ok(Some(out)) = answer.await else { return };
            busy.set(true);
            note.set(words.writing.into());
            let target = out.clone();
            let result = blocking(move || pack.write(&c, &target)).await;
            busy.set(false);
            match result.map_err(anyhow::Error::from).flatten() {
                Ok(done) => {
                    // 内容包本来就把内容加在空表后面，不必提醒
                    let notes = done.warnings.iter();
                    let notes = notes.filter(|w| !w.starts_with("新内容加在表尾"));
                    let notes: Vec<_> = notes.map(|w| say(w)).collect();
                    let notice =
                        (!notes.is_empty()).then(|| Dialog::notice(words.title, notes.join("\n")));
                    model.dialog.set(notice);
                    let path = out.display().to_string();
                    model.status.set((words.written)(&path));
                }
                Err(e) => note.set(explain(&e)),
            }
        });
    };
    row()
        .flex_shrink(1.)
        .child(
            scroller().flex_shrink(1.).child(
                row()
                    .gap(px(9.))
                    .px(px(18.))
                    .py(px(14.))
                    .child(text(draft.about).font_weight(FontWeight::SEMIBOLD))
                    .child(muted(words.about))
                    .child(field(tr().common.name, entry(tr().common.name, name, "")))
                    .child(field(words.version, entry(words.version, version, "1.0")))
                    .child(field(words.author, entry(words.author, author, "")))
                    .child(field(
                        words.license,
                        entry(words.license, license, words.license_hint),
                    ))
                    .child(when(
                        move || note.with(|n| !n.is_empty()),
                        move || {
                            text(move || note.get())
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
                .px(px(14.))
                .py(px(10.))
                .child(primary(
                    || tr().merge.write.to_owned(),
                    move || !busy.get() && name.with(|n| !n.trim().is_empty()),
                    write,
                )),
        )
}

/// Windows 的长路径写法，文件对话框认不出来。
fn short(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    let plain = text.strip_prefix(r"\\?\");
    let plain = plain.filter(|p| p.as_bytes().get(1) == Some(&b':'));
    plain.map_or_else(|| path.to_owned(), PathBuf::from)
}

/// 复制整个 MOD，完成后打开副本。
pub fn clone(model: Model) {
    let Some(c) = model.current() else { return };
    let root = c.directories().0.to_owned();
    let name = root.file_name().unwrap_or_default().to_string_lossy();
    let mut dialog = file_dialog()
        .title(tr().merge.clone_where)
        .file_name(format!("{name}_copy"));
    if let Some(parent) = root.parent() {
        dialog = dialog.directory(short(parent));
    }
    let answer = dialog.save_file();
    model.task(async move {
        let Ok(Some(out)) = answer.await else { return };
        // 复制期间不接受写入，副本才完整
        model.editing.set(false);
        model.opening.set(true);
        model.status.set(tr().merge.cloning.into());
        let target = out.clone();
        let result = blocking(move || new_module(&root, &target)).await;
        model.opening.set(false);
        let path = out.display().to_string();
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(_) => model.switch(out, (tr().merge.cloned)(&path)),
            Err(e) => {
                model.status.set(String::new());
                let notice = Dialog::notice(tr().merge.cannot_clone, explain(&e));
                model.dialog.set(Some(notice));
            }
        }
    });
}

/// 合并后定位到新加入的兵种或物品。
pub fn reveal(model: Model, c: &Library, plan: &crate::transfer::Plan) {
    let find = |kind: &str| {
        let mut rows = plan.mapping.iter().filter(|m| m["kind"] == kind);
        rows.find_map(|m| m["to"].as_str())
    };
    let troop = find("troop").and_then(|id| c.roster.troops.iter().position(|t| t.id == id));
    let item = find("item").and_then(|id| c.roster.items.iter().position(|i| i.id == id));
    match (troop, item) {
        (Some(id), _) => model.go(Page::Troop, Some(id)),
        (None, Some(id)) => model.go(Page::Item, Some(id)),
        _ => {}
    }
}
