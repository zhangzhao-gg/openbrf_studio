/*
 * [INPUT]: 当前视口、正在查看的贴图、选中的网格或正在播放的动画
 * [OUTPUT]: 用户选定位置的新 PNG 或 SMD
 * [POS]: 窗口的文件导出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    dialogs::Dialog,
    model::Model,
    words::{explain, tr},
};
use crate::{Catalog, resources, viewport::Offscreen};
use nsh_core::{file_dialog::FileFilter, prelude::*};
use std::{io::Write, path::PathBuf};

/// 贴图按原尺寸导出解码后的 RGBA，三维画面按当前镜头和姿态导出。
pub fn export(model: Model) {
    let Some(library) = model.current() else {
        return;
    };
    let (flat, shown, name) = untracked(|| {
        let asset = !matches!(
            model.page.get(),
            super::filter::Page::Mesh | super::filter::Page::Item | super::filter::Page::Troop
        );
        (asset, model.flat.with(|f| f.shown.clone()), model.title())
    });
    let stage = model.stage();
    if stage.read(|s| s.actors.is_empty()) || (flat && shown.is_none()) {
        return model.dialog.set(Some(Dialog::notice(
            tr().export.cannot,
            tr().export.nothing,
        )));
    }
    let name = match &shown {
        Some((id, _)) => library.images[*id].file.clone().map_or(name, |file| {
            file.rsplit_once('.')
                .map_or(file.clone(), |(stem, _)| stem.to_owned())
        }),
        None => name,
    };
    let answer = file_dialog()
        .title(tr().export.png)
        .file_name(resources::png_name(&name))
        .filter(FileFilter::new("PNG", ["png"]))
        .save_file();
    model.task(async move {
        let Ok(Some(mut path)) = answer.await else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("png");
        }
        let target: PathBuf = path.clone();
        let result = blocking(move || match shown {
            Some((id, _)) => library.image_info(id, Some(&target)).map(drop),
            None => {
                let (width, height) = (1600, 1200);
                let pixels = {
                    let mut gpu = Offscreen::new()?;
                    stage.snapshot(width, height, |view| gpu.render(width, height, view))?
                };
                resources::new_png(&target, |file| {
                    let mut encoder = png::Encoder::new(file, width, height);
                    encoder.set_color(png::ColorType::Rgba);
                    encoder.set_depth(png::BitDepth::Eight);
                    Ok(encoder.write_header()?.write_image_data(&pixels)?)
                })
            }
        })
        .await;
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(()) => model
                .status
                .set((tr().common.exported)(&path.display().to_string())),
            Err(e) => model
                .dialog
                .set(Some(Dialog::notice(tr().export.failed, explain(&e)))),
        }
    });
}

/// 选中的网格写进同一个文件，各自保留材质。
pub fn meshes(model: Model) {
    let ids = untracked(|| model.selection.with(|s| s.ids.clone()));
    save_smd(model, model.title(), move |c| {
        c.smd(&ids, 0, None).map(|(text, _)| text)
    });
}

/// 正在播放的动作所用的整段动画。
pub fn motion(model: Model) {
    let Some(c) = model.current() else { return };
    let (name, variant) = untracked(|| model.playback.with(|p| (p.action.clone(), p.variant)));
    let action = c.roster.actions.iter().find(|a| a.name == name);
    let clip = action.and_then(|a| a.variants.get(variant)?.clip);
    let Some(clip) = clip else {
        return model.dialog.set(Some(Dialog::notice(
            tr().export.cannot,
            tr().export.no_action,
        )));
    };
    let title = c.animations[clip].record.name.clone();
    save_smd(model, title, move |c| {
        c.motion_smd(clip, None).map(|(text, _)| text)
    });
}

fn save_smd(
    model: Model,
    name: String,
    build: impl FnOnce(&Catalog) -> anyhow::Result<String> + Send + 'static,
) {
    let Some(library) = model.current() else {
        return;
    };
    let answer = file_dialog()
        .title(tr().export.smd)
        .file_name(format!("{name}.smd"))
        .filter(FileFilter::new("SMD", ["smd"]))
        .save_file();
    model.task(async move {
        let Ok(Some(mut path)) = answer.await else {
            return;
        };
        if path.extension().is_none() {
            path.set_extension("smd");
        }
        let target = path.clone();
        let result = blocking(move || {
            let text = build(&library)?;
            resources::new_file(&target, "smd", |file| Ok(file.write_all(text.as_bytes())?))
        })
        .await;
        match result.map_err(anyhow::Error::from).flatten() {
            Ok(()) => model
                .status
                .set((tr().common.exported)(&path.display().to_string())),
            Err(e) => model
                .dialog
                .set(Some(Dialog::notice(tr().export.failed, explain(&e)))),
        }
    });
}
