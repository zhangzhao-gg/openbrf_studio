/*
 * [INPUT]: 已校验的修改请求、贴图序列、索引和 BRF 原始字节
 * [OUTPUT]: 限定到单个字段或网格的差异与潜在引用范围
 * [POS]: 编辑层的资源校验与定点替换
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Change, Difference};
use crate::{Catalog, Entry, MAP_NAMES, Material, Mesh, brf, key};
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::{collections::BTreeSet, ops::Range};

#[derive(Serialize, PartialEq, Debug)]
pub struct Impact {
    pub meshes: BTreeSet<usize>,
    pub items: BTreeSet<usize>,
    pub troops: BTreeSet<usize>,
}

fn unique<'a, T>(mut hits: impl Iterator<Item = &'a Entry<T>>, name: &str) -> Result<&'a T> {
    let first = hits.next().with_context(|| format!("包内没有 {name}"))?;
    ensure!(hits.next().is_none(), "同包内 {name} 重名，不能唯一定位");
    Ok(&first.record)
}

fn replace(bytes: &mut Vec<u8>, range: Range<usize>, name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 255
            && name.trim() == name
            && name.bytes().all(|b| (32..=126).contains(&b))
            && !name.contains(['/', '\\']),
        "新资源名必须是 1 到 255 字节的可打印 ASCII 名称，不能含路径"
    );
    let len = (name.len() as u32).to_le_bytes();
    bytes.splice(range, len.into_iter().chain(name.bytes()));
    Ok(())
}

impl Catalog {
    fn edit_mesh(&self, id: usize, name: &str) -> Result<&Mesh> {
        unique(
            self.meshes
                .iter()
                .filter(|e| e.source == id && e.record.name == name),
            name,
        )
    }
    fn edit_material(&self, id: usize, name: &str) -> Result<&Material> {
        unique(
            self.materials
                .get(&name.to_ascii_lowercase())
                .into_iter()
                .flatten()
                .filter(|e| e.source == id && e.record.name == name),
            name,
        )
    }

    fn texture_ref(&self, id: usize, name: &str) -> Result<String> {
        if name.eq_ignore_ascii_case("none") {
            return Ok("none".into());
        }
        if let Some(index) = self.sequence(name) {
            let image = &self.images[index];
            ensure!(image.frames.iter().all(Option::is_some), "贴图序列存在缺帧");
            return Ok(image.name.clone());
        }
        let file = self.texture_path(id, name).context("未找到目标 DDS")?;
        let stem = file
            .file_stem()
            .and_then(|s| s.to_str())
            .context("无效贴图名")?;
        ensure!(key(name) == stem.to_ascii_lowercase(), "贴图名不一致");
        Ok(stem.to_owned())
    }

    pub(super) fn patch(
        &self,
        id: usize,
        change: &Change,
        bytes: &mut Vec<u8>,
    ) -> Result<Difference> {
        match change {
            Change::Assign { mesh, to } => {
                let m = self.edit_mesh(id, mesh)?;
                let candidates = self.candidates(id, to);
                let target = candidates.first().context("找不到目标材质")?;
                ensure!(
                    target.name == to,
                    "目标材质大小写不匹配，应为 {}",
                    target.name
                );
                replace(bytes, m.material_bytes.clone(), to)?;
                Ok(Difference {
                    target: mesh.clone(),
                    field: "material".into(),
                    before: m.material.clone(),
                    after: to.clone(),
                })
            }
            Change::Retexture { material, slot, to } => {
                let m = self.edit_material(id, material)?;
                let index = MAP_NAMES
                    .iter()
                    .position(|s| s == slot)
                    .context("无效的贴图槽")?;
                let next = self.texture_ref(id, to)?;
                replace(bytes, m.map_bytes[index].clone(), &next)?;
                Ok(Difference {
                    target: material.clone(),
                    field: slot.clone(),
                    before: m.maps[index].clone(),
                    after: next,
                })
            }
            Change::Transform {
                mesh,
                scale,
                offset,
                rotate,
            } => {
                let m = self.edit_mesh(id, mesh)?;
                m.transform(bytes, *scale, *offset, *rotate)?;
                let bank = brf::parse(bytes)?;
                let next = bank
                    .meshes
                    .iter()
                    .find(|m| &m.name == mesh)
                    .context("修改后缺少网格")?;
                let bounds = |m: &Mesh| serde_json::to_string(&m.bounds);
                Ok(Difference {
                    target: mesh.clone(),
                    field: "geometry".into(),
                    before: bounds(m)?,
                    after: bounds(next)?,
                })
            }
            Change::Revert => bail!("回退必须从备份读取"),
        }
    }

    pub(super) fn impact(&self, id: usize, diff: &Difference) -> Impact {
        let is_map = MAP_NAMES.contains(&diff.field.as_str());
        let meshes: BTreeSet<_> = self
            .meshes
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if is_map {
                    e.record.material.eq_ignore_ascii_case(&diff.target)
                } else {
                    e.source == id && e.record.name == diff.target
                }
            })
            .map(|(i, _)| i)
            .collect();
        let items: BTreeSet<_> = self
            .roster
            .items
            .iter()
            .filter(|it| {
                it.models
                    .iter()
                    .flat_map(|m| &m.parts)
                    .any(|i| meshes.contains(i))
            })
            .map(|it| it.index)
            .collect();
        let troops = self
            .roster
            .troops
            .iter()
            .filter(|t| t.inventory.iter().any(|i| items.contains(i)))
            .map(|t| t.index)
            .collect();
        Impact {
            meshes,
            items,
            troops,
        }
    }
}
