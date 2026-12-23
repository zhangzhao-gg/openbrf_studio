/*
 * [INPUT]: Catalog 与查询参数
 * [OUTPUT]: 使用指定资源或其序列帧的对象集合
 * [POS]: 桌面和命令行共用的资源引用查询
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::Catalog;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::BTreeSet;
#[derive(clap::ValueEnum, serde::Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Reference {
    Item,
    Mesh,
    Material,
    Texture,
}

pub fn users(c: &Catalog, kind: Reference, name: &str) -> Result<Value> {
    let r = &c.roster;
    let mut definitions = vec![];
    let mut meshes = BTreeSet::new();
    let mut items = BTreeSet::new();
    let mut troops = BTreeSet::new();
    match kind {
        Reference::Item => {
            items.insert(r.item_id(name)?);
        }
        Reference::Mesh => {
            meshes.extend(r.mesh_parts(name));
            for (i, m) in c.meshes.iter().enumerate() {
                if m.record.name.eq_ignore_ascii_case(name) || name == format!("#{i}") {
                    meshes.insert(i);
                }
            }
        }
        Reference::Material | Reference::Texture => {
            let mut materials = BTreeSet::new();
            let target = crate::key(name);
            let parent = c.frame_parent(name);
            if matches!(kind, Reference::Material) {
                materials.insert(name.to_ascii_lowercase());
            }
            for (i, m) in c.materials().enumerate() {
                let hit = match kind {
                    Reference::Texture => m.record.maps.iter().any(|t| {
                        !t.eq_ignore_ascii_case("none")
                            && !t.is_empty()
                            && (crate::key(t) == target
                                || parent.is_some_and(|i| c.sequence(t) == Some(i)))
                    }),
                    _ => m.record.name.eq_ignore_ascii_case(name),
                };
                if hit {
                    definitions.push(json!({"index":i,"name":m.record.name,"source":c.summary.archives[m.source].file}));
                    materials.insert(m.record.name.to_ascii_lowercase());
                }
            }
            for (i, m) in c.meshes.iter().enumerate() {
                if materials.contains(&m.record.material.to_ascii_lowercase()) {
                    meshes.insert(i);
                }
            }
        }
    }
    for it in &r.items {
        if it
            .models
            .iter()
            .flat_map(|m| m.parts.iter())
            .any(|id| meshes.contains(id))
        {
            items.insert(it.index);
        }
    }
    for troop in &r.troops {
        if troop.inventory.iter().any(|i| items.contains(i)) {
            troops.insert(troop.index);
        }
    }
    Ok(json!({
        "materials":definitions,
        "meshes":meshes.iter().map(|&i|json!({"index":i,"name":c.meshes[i].record.name})).collect::<Vec<_>>(),
        "items":items.iter().map(|&i|json!({"index":i,"id":r.items[i].id,"name":r.items[i].name})).collect::<Vec<_>>(),
        "troops":troops.iter().map(|&i|json!({"index":i,"id":r.troops[i].id,"name":r.troops[i].name})).collect::<Vec<_>>()
    }))
}
