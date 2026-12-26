/*
 * [INPUT]: 当前视口或正在查看的贴图
 * [OUTPUT]: 用户选定位置的新 PNG
 * [POS]: 窗口的图片导出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{dialogs::Dialog, model::Model};
use crate::{resources, viewport::Offscreen};
use nsh_core::{file_dialog::FileFilter, prelude::*};
use std::path::PathBuf;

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
        return model
            .dialog
            .set(Some(Dialog::notice("无法导出", "请先选中可预览的资源。")));
    }
    let name = match &shown {
        Some((id, _)) => library.images[*id].file.clone().map_or(name, |file| {
            file.rsplit_once('.')
                .map_or(file.clone(), |(stem, _)| stem.to_owned())
        }),
        None => name,
    };
    let answer = file_dialog()
        .title("导出新的 PNG 文件")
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
            Ok(()) => model.status.set(format!("已导出 {}", path.display())),
            Err(e) => model
                .dialog
                .set(Some(Dialog::notice("导出失败", format!("{e:#}")))),
        }
    });
}
