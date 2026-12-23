/*
 * [INPUT]: 进程指定的目标路径、预览请求及 WebGL 生成的 PNG
 * [OUTPUT]: 新建的本地 PNG、结构化状态、进程退出码
 * [POS]: 仅供 render 子命令启用的桌面文件输出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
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

impl Export {
    fn save(&self, image: &str) -> Result<()> {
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
        ensure!(
            self.job["width"] == width && self.job["height"] == height,
            "画布尺寸与请求不符"
        );
        let mut f = tempfile::NamedTempFile::new_in(
            std::env::current_dir()?
                .join(&self.path)
                .parent()
                .context("输出目录无效")?,
        )?;
        f.write_all(&png)?;
        f.as_file().sync_all()?;
        f.persist_noclobber(&self.path)?;
        Ok(())
    }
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
        j.save(&image)
    } else {
        Err(anyhow::anyhow!(error))
    };
    match res {
        Ok(()) => {
            if j.as_json {
                println!(
                    "{}",
                    json!({"path":j.path,"width":j.job["width"],"height":j.job["height"],"warnings":warnings})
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
