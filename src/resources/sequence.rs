/*
 * [INPUT]: BRF 贴图标志位、DDS 索引与资源包顺序
 * [OUTPUT]: 逻辑序列、编号到实际图像和反向引用的映射
 * [POS]: 贴图解析与播放、导出、检查的共享规则
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::Image;
use crate::{Catalog, Source, key, project::Textures};
use anyhow::{Context, Result, ensure};
use std::collections::HashMap;

pub(crate) fn link_sequences(
    files: &Textures,
    sources: &[Source],
    images: &mut [Image],
) -> Result<HashMap<String, usize>> {
    let mut sequences = HashMap::new();
    if images.iter().all(|t| t.frames.is_empty()) {
        return Ok(sequences);
    }
    let mut physical = HashMap::new();
    for (id, image) in images.iter().enumerate() {
        if let Some(path) = &image.path {
            physical.entry(path.clone()).or_insert(id);
        }
    }
    for index in 0..images.len() {
        let image = &mut images[index];
        if image.frames.is_empty() {
            continue;
        }
        let base = image.name.to_ascii_lowercase();
        sequences.entry(key(&base)).or_insert(index);
        let source = image.source.context("序列缺少来源")?;
        let dir = sources[source].path.parent().context("无效包路径")?;
        for (i, id) in image.frames.iter_mut().enumerate() {
            let name = format!("{base}_{i}");
            *id = files
                .resolve(dir, &name)
                .and_then(|p| physical.get(p))
                .copied();
        }
        // 预览用第 0 帧。缺帧保留原序号，不让其他帧向前补位。
        if let Some(first) = image.frames[0] {
            let [dst, src] = images
                .get_disjoint_mut([index, first])
                .context("贴图序列不能引用自身")?;
            dst.file.clone_from(&src.file);
            dst.folder.clone_from(&src.folder);
            dst.provider = src.provider;
            dst.path.clone_from(&src.path);
        }
    }
    Ok(sequences)
}

impl Catalog {
    pub(crate) fn sequence(&self, name: &str) -> Option<usize> {
        self.sequences.get(&key(name)).copied()
    }
    pub(super) fn frame_parent(&self, name: &str) -> Option<usize> {
        let key = key(name);
        let (base, n) = key.rsplit_once('_')?;
        let frame = n.parse::<usize>().ok()?;
        let id = *self.sequences.get(base)?;
        (frame < self.images[id].frames.len() && n == frame.to_string()).then_some(id)
    }
    pub fn image_frame(&self, id: usize, frame: usize) -> Result<usize> {
        let image = self.images.get(id).context("贴图编号无效")?;
        if image.frames.is_empty() {
            ensure!(frame == 0, "静态贴图只有第 0 帧");
            return Ok(id);
        }
        image
            .frames
            .get(frame)
            .context("贴图帧号越界")?
            .with_context(|| format!("缺少 {}_{frame}.dds", image.name))
    }
}
