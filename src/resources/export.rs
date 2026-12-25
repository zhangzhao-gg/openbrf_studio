/*
 * [INPUT]: 静态或多帧贴图索引、可选的导出位置与像素来源
 * [OUTPUT]: 贴图元数据与不会覆盖已有文件的本地 PNG
 * [POS]: 命令行和桌面共用的贴图输出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Catalog, dds, key};
use anyhow::{Context, Result, ensure};
use std::{fs::File, path::Path};

/// 资源名来自 MOD 文件，只保留文字、数字、横线和下划线作为建议的文件名。
pub fn png_name(name: &str) -> String {
    let safe: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_'))
        .take(80)
        .collect();
    let stem = if safe.is_empty() { "preview" } else { &safe };
    format!("{stem}.png")
}

pub fn new_png(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    new_file(path, "png", write)
}

/// 写完整后才出现在目标位置，不覆盖已有文件。
pub fn new_file(
    path: &Path,
    extension: &str,
    write: impl FnOnce(&mut File) -> Result<()>,
) -> Result<()> {
    ensure!(
        path.extension()
            .is_some_and(|s| s.eq_ignore_ascii_case(extension)),
        "请使用 .{extension} 扩展名"
    );
    ensure!(!path.try_exists()?, "文件已存在，请使用新文件名");
    let absolute = std::env::current_dir()?.join(path);
    let mut f = tempfile::NamedTempFile::new_in(absolute.parent().context("输出目录无效")?)?;
    write(f.as_file_mut())?;
    f.as_file().sync_all()?;
    f.persist_noclobber(absolute)?;
    Ok(())
}

impl Catalog {
    pub fn image_id(&self, query: &str) -> Result<usize> {
        if let Some(index) = query.strip_prefix('#') {
            let id = index.parse().context("无效贴图编号")?;
            ensure!(id < self.images.len(), "贴图编号越界");
            return Ok(id);
        }
        let name = key(query);
        let mut matches = self.images.iter().enumerate().filter(|(_, image)| {
            (image.path.is_some() || !image.frames.is_empty()) && key(&image.name) == name
        });
        let (id, first) = matches.next().context("找不到该贴图的 DDS 文件")?;
        ensure!(
            matches.all(|(_, i)| i.path == first.path && i.frames == first.frames),
            "存在多个同名 DDS，用 list textures 查找后以 #编号 选择"
        );
        Ok(id)
    }
    pub fn image_info(&self, id: usize, export: Option<&Path>) -> Result<dds::Info> {
        let row = self.images.get(id).context("贴图编号无效")?;
        let surface = dds::Surface::open(row.path.as_deref().context("未匹配 DDS 文件")?)?;
        let meta = surface.info.clone();
        if let Some(file) = export {
            new_png(file, |out| surface.png(out))?;
        }
        Ok(meta)
    }
}
