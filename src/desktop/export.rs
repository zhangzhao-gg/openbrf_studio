/*
 * [INPUT]: 系统保存窗口、WebGL 画布及 DDS 图像
 * [OUTPUT]: 新建的本地 PNG
 * [POS]: 桌面的 PNG 文件输出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Reply, Shared, current};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use openbrf_studio::resources::new_png;
use std::io::Write;
use tauri::State;

fn save_canvas(path: &std::path::Path, image: &str) -> Result<()> {
    let data = image
        .strip_prefix("data:image/png;base64,")
        .context("未收到 PNG")?;
    ensure!(data.len() < 100 * 1024 * 1024, "图像过大");
    let png = STANDARD.decode(data)?;
    ensure!(
        png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() >= 33 && &png[12..16] == b"IHDR",
        "PNG 数据异常"
    );
    new_png(path, |f| Ok(f.write_all(&png)?))
}

#[tauri::command]
pub(super) async fn save_preview(
    name: String,
    image: Option<String>,
    texture: Option<usize>,
    state: State<'_, Shared>,
) -> Reply<Option<String>> {
    let catalog = current(&state)?;
    let safe: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        .take(80)
        .collect();
    let file = if safe.is_empty() {
        "preview".into()
    } else {
        safe
    };
    let Some(chosen) = rfd::AsyncFileDialog::new()
        .set_title("导出新的 PNG 文件")
        .add_filter("PNG", &["png"])
        .set_file_name(format!("{file}.png"))
        .save_file()
        .await
    else {
        return Ok(None);
    };
    let mut path = chosen.path().to_owned();
    if path.extension().is_none() {
        path.set_extension("png");
    }
    tauri::async_runtime::spawn_blocking(move || {
        let result = match (texture, image) {
            (Some(id), None) => catalog.image_info(id, Some(&path)).map(|_| ()),
            (None, Some(value)) => save_canvas(&path, &value),
            _ => return Err("请选择一张贴图或一个视口".to_owned()),
        };
        result.map_err(|e| format!("{e:#}"))?;
        Ok(Some(path.display().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
}
