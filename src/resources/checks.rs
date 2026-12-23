/*
 * [INPUT]: Catalog 与查询参数
 * [OUTPUT]: 可定位的序列缺帧、资源、兵种和装备异常与计数
 * [POS]: 桌面和命令行共用的资源检查
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::Catalog;
use crate::warband::Selection;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;

pub fn check(c: &Catalog, deep: bool) -> Result<Value> {
    let mut issues: Vec<Value> = vec![];
    let mut empty = vec![];
    let mut absent = vec![];
    for it in &c.roster.items {
        for m in &it.models {
            if m.parts.is_empty() {
                issues.push(
                    json!({"type":"missing_mesh","item":it.index,"model":m.name,"role":m.role}),
                );
            }
        }
    }
    for t in &c.roster.troops {
        let out = c.outfit(&Selection {
            troop: Some(t.index),
            ..Default::default()
        })?;
        if !out.warnings.is_empty() {
            issues.push(json!({"type":"loadout","troop":t.index,"warnings":out.warnings}));
        }
    }
    let mut textures = BTreeSet::new();
    for (i, m) in c.meshes.iter().enumerate() {
        if m.record.triangles == 0 {
            empty.push(i);
        }
        let t = c.trace(i)?;
        if t.materials.is_empty() {
            absent.push(i);
        }
        if let Some(material) = t.materials.first() {
            for map in &material.maps {
                if map.file.is_none() && c.sequence(map.name).is_none() {
                    textures.insert((material.name, map.name));
                }
            }
        }
        if deep && let Err(e) = c.geometry(i) {
            issues.push(json!({"type":"geometry","mesh":i,"error":e.to_string()}));
        }
    }
    for (mat, name) in textures {
        issues.push(json!({"type":"missing_dds","material":mat,"name":name}));
    }
    for (index, image) in c.images.iter().enumerate() {
        for (frame, id) in image.frames.iter().enumerate() {
            if id.is_none() {
                issues.push(
                    json!({"type":"missing_frame","index":index,"name":image.name,"frame":frame}),
                );
            }
        }
    }
    if deep {
        let mut decoded = BTreeSet::new();
        for (i, image) in c.images.iter().enumerate() {
            let Some(path) = &image.path else { continue };
            if decoded.insert(path)
                && let Err(e) = crate::dds::Surface::open(path).and_then(|img| img.rows(|_| Ok(())))
            {
                issues.push(
                    json!({"type":"texture","index":i,"file":image.file,"error":e.to_string()}),
                );
            }
        }
        for i in 0..c.animations.len() {
            if let Err(e) = c.clip(i) {
                issues.push(json!({"type":"animation","index":i,"error":e.to_string()}));
            }
        }
    }
    Ok(
        json!({"missing_packages":c.summary.missing,"warnings":c.summary.warnings,"deep":deep,
        "mesh_count":c.meshes.len(),"empty_meshes":empty.len(),"unresolved_material_references":absent.len(),
        "empty_mesh_ids":empty,"unresolved_mesh_ids":absent,"dds_count":c.summary.dds_count,
        "unmatched_texture_ids":c.images.iter().enumerate().filter_map(|(i,t)|(t.frames.is_empty() && t.file.is_none()).then_some(i)).collect::<Vec<_>>(),
        "animation_count":c.animations.len(),"issue_count":issues.len(),"issues":issues}),
    )
}
