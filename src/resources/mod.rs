/*
 * [INPUT]: BRF 贴图定义、MOD 和本体 DDS 文件索引
 * [OUTPUT]: 贴图条目、序列帧、已解析的来源、像素与可取消的深度检查
 * [POS]: 桌面与命令行共用的资源目录
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod checks;
mod deep;
mod export;
pub use crate::dds::Info;
pub use export::new_png;
mod references;
mod sequence;
use crate::{Catalog, Source, dds, filename, origin, project::Textures};
use anyhow::{Context, Result};
pub use checks::{check, check_with_scan};
pub(crate) use deep::CheckCache;
pub use deep::Scan;
pub(crate) use references::Links;
pub use references::{Reference, users};
pub(crate) use sequence::link_sequences;
use serde::Serialize;
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Image {
    pub name: String,
    pub source: Option<usize>,
    pub origin: &'static str,
    pub flags: Option<u32>,
    pub file: Option<String>,
    pub folder: Option<String>,
    pub provider: Option<&'static str>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub frames: Vec<Option<usize>>,
    #[serde(skip)]
    pub(crate) path: Option<PathBuf>,
}
impl Image {
    fn from_file(root: &Path, path: &Path) -> Self {
        let file = filename(path);
        let location = origin(root, path);
        Self {
            name: file.clone(),
            source: None,
            origin: location,
            flags: None,
            frames: vec![],
            file: Some(file),
            folder: path.parent().map(filename),
            provider: Some(location),
            path: Some(path.to_owned()),
        }
    }
    pub(crate) fn definition(
        root: &Path,
        bank: &Source,
        id: usize,
        name: String,
        flags: u32,
        path: Option<&PathBuf>,
    ) -> Self {
        let frames = vec![None; (((flags >> 24) & 15) * 4) as usize];
        let path = path.filter(|_| frames.is_empty());
        Self {
            name,
            frames,
            source: Some(id),
            origin: bank.origin,
            flags: Some(flags),
            file: path.map(|p| filename(p)),
            folder: path.and_then(|p| p.parent()).map(filename),
            provider: path.map(|p| origin(root, p)),
            path: path.cloned(),
        }
    }
}

pub(crate) fn include_extra_files(root: &Path, files: &Textures, images: &mut Vec<Image>) {
    let used = images
        .iter()
        .filter_map(|i| i.path.clone())
        .collect::<HashSet<_>>();
    for file in files.all().filter(|p| !used.contains(*p)) {
        images.push(Image::from_file(root, file));
    }
}

impl Catalog {
    pub fn image_pixels(&self, id: usize, small: bool) -> Result<Vec<u8>> {
        let image = self.images.get(id).context("贴图编号无效")?;
        let path = image.path.as_ref().context("未匹配 DDS 文件")?;
        dds::rgba(path, small)
    }

    pub fn resource_index(&self) -> serde_json::Value {
        let mut index = std::collections::HashMap::new();
        for (id, img) in self.images.iter().enumerate() {
            if img.frames.is_empty()
                && let Some(path) = &img.path
            {
                index.entry(path).or_insert(id);
            }
        }
        let mut materials = vec![];
        for m in self.materials() {
            let mut row = serde_json::json!(m);
            let ids = m.record.maps.each_ref().map(|name| {
                self.sequence(name).or_else(|| {
                    self.texture_path(m.source, name)
                        .and_then(|path| index.get(path))
                        .copied()
                })
            });
            row["images"] = serde_json::json!(ids);
            materials.push(row);
        }
        serde_json::json!({"materials":materials,"textures":self.images})
    }
}
