/*
 * [INPUT]: 进程参数或系统保存窗口、WebGL 画布及 DDS 图像
 * [OUTPUT]: 新建的本地 PNG、指定网格编号、结构化状态和进程退出码
 * [POS]: 桌面和 render 子命令共用的 PNG 文件输出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Reply, Shared, current};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use openbrf_studio::resources::new_png;
use serde_json::{Value, json};
use std::{io::Write, path::PathBuf};
use tauri::{AppHandle, State};

pub struct Export {
    pub job: Value,
    pub path: PathBuf,
    pub as_json: bool,
}

#[tauri::command]
pub(super) fn export_job(job: State<'_, Option<Export>>) -> Option<Value> {
    job.inner().as_ref().map(|j| j.job.clone())
}

fn save_canvas(path: &std::path::Path, image: &str, job: Option<&Value>) -> Result<()> {
    let data = image
        .strip_prefix("data:image/png;base64,")
        .context("未收到 PNG")?;
    ensure!(data.len() < 100 * 1024 * 1024, "图像过大");
    let png = STANDARD.decode(data)?;
    ensure!(
        png.starts_with(b"\x89PNG\r\n\x1a\n") && png.len() >= 33 && &png[12..16] == b"IHDR",
        "PNG 数据异常"
    );
    let width = u32::from_be_bytes(png[16..20].try_into()?);
    let height = u32::from_be_bytes(png[20..24].try_into()?);
    if let Some(job) = job {
        ensure!(
            job["width"] == width && job["height"] == height,
            "画布尺寸与请求不符"
        );
    }
    new_png(path, |f| Ok(f.write_all(&png)?))
}

#[tauri::command]
pub(super) async fn save_preview(
    name: String,
    image: Option<String>,
    texture: Option<usize>,
    state: State<'_, Shared>,
    job: State<'_, Option<Export>>,
) -> Reply<Option<String>> {
    if job.inner().is_some() {
        return Err("渲染任务不能打开保存窗口".into());
    }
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
            (None, Some(value)) => save_canvas(&path, &value, None),
            _ => return Err("请选择一张贴图或一个视口".to_owned()),
        };
        result.map_err(|e| format!("{e:#}"))?;
        Ok(Some(path.display().to_string()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) fn finish_export(
    job: State<'_, Option<Export>>,
    app: AppHandle,
    image: String,
    error: String,
    warnings: Vec<String>,
) -> Result<(), String> {
    let Some(j) = job.inner().as_ref() else {
        return Err("没有导出任务".into());
    };
    let res = if error.is_empty() {
        save_canvas(&j.path, &image, Some(&j.job))
    } else {
        Err(anyhow::anyhow!(error))
    };
    match res {
        Ok(()) => {
            if j.as_json {
                println!(
                    "{}",
                    json!({"path":j.path,"width":j.job["width"],"height":j.job["height"],"meshes":j.job["meshes"],"warnings":warnings})
                );
            } else {
                println!("已导出 {}", j.path.display());
                for warning in warnings {
                    eprintln!("? {warning}");
                }
            }
            app.exit(0);
        }
        Err(e) => {
            if j.as_json {
                eprintln!("{}", json!({"error":format!("{e:#}")}));
            } else {
                eprintln!("{e:#}");
            }
            app.exit(1);
        }
    }
    Ok(())
}
