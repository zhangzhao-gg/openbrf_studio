/*
 * [INPUT]: Catalog、深度检查选项和可取消的 Scan
 * [OUTPUT]: 可定位的序列缺帧、资源、兵种和装备异常与计数
 * [POS]: 桌面和命令行共用的资源检查
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Scan, deep, helmets};
use crate::warband::Selection;
use crate::{Catalog, parallel};
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};

pub fn check(c: &Catalog, deep: bool) -> Result<Value> {
    check_with_scan(c, deep.then(Scan::default).as_ref())
}

pub fn check_with_scan(c: &Catalog, scan: Option<&Scan>) -> Result<Value> {
    let deep = scan.is_some();
    if let Some(scan) = scan {
        scan.active()?;
    }
    let mut issues: Vec<Value> = vec![];
    let mut empty = vec![];
    let mut absent = vec![];
    for (source, archive) in c.summary.archives.iter().enumerate() {
        if let Some(error) = &archive.error {
            issues
                .push(json!({"type":"archive","source":source,"file":archive.file,"error":error}));
        }
    }
    for it in &c.roster.items {
        for m in &it.models {
            if m.parts.is_empty() {
                issues.push(
                    json!({"type":"missing_mesh","item":it.index,"model":m.name,"role":m.role}),
                );
            }
        }
    }
    issues.extend(helmets::misplaced(c));
    let outfits = parallel::map(&c.roster.troops, |t| {
        c.outfit(&Selection {
            troop: Some(t.index),
            ..Default::default()
        })
    });
    for (t, out) in c.roster.troops.iter().zip(outfits) {
        let out = out?;
        if !out.warnings.is_empty() {
            issues.push(json!({"type":"loadout","troop":t.index,"warnings":out.warnings}));
        }
    }
    let mut textures = BTreeSet::new();
    let mut resolved = HashMap::new();
    for (i, m) in c.meshes.iter().enumerate() {
        if m.record.triangles == 0 {
            empty.push(i);
        }
        // 同一资源包里的同名材质解析结果相同
        let found = *resolved
            .entry((m.source, m.record.material.as_str()))
            .or_insert_with(|| {
                let materials = c.candidates(m.source, &m.record.material);
                if let Some(material) = materials.first() {
                    for map in &material.maps {
                        if map.file.is_none() && c.sequence(map.name).is_none() {
                            textures.insert((material.name, map.name));
                        }
                    }
                }
                !materials.is_empty()
            });
        if !found {
            absent.push(i);
        }
    }
    let errors = scan
        .map(|s| deep::validate(c, s))
        .transpose()?
        .unwrap_or_default();
    issues.extend(errors.meshes);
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
    issues.extend(errors.other);
    Ok(
        json!({"missing_packages":c.summary.missing,"warnings":c.summary.warnings,"deep":deep,
        "mesh_count":c.meshes.len(),"empty_meshes":empty.len(),"unresolved_material_references":absent.len(),
        "empty_mesh_ids":empty,"unresolved_mesh_ids":absent,"dds_count":c.summary.dds_count,
        "unmatched_texture_ids":c.images.iter().enumerate().filter_map(|(i,t)|(t.frames.is_empty() && t.file.is_none()).then_some(i)).collect::<Vec<_>>(),
        "animation_count":c.animations.len(),"issue_count":issues.len(),"issues":issues}),
    )
}
