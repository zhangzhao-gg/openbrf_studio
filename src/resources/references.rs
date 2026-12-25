/*
 * [INPUT]: Catalog 与查询参数
 * [OUTPUT]: 使用指定资源或其序列帧的对象集合
 * [POS]: 桌面和命令行共用的资源引用查询
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::Catalog;
use anyhow::Result;
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
#[derive(clap::ValueEnum, serde::Deserialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub enum Reference {
    Item,
    Mesh,
    Material,
    Texture,
}

/// 各类资源之间的反向关系，首次反查时建立。
pub(crate) struct Links {
    /// 贴图名到材质序号，序号与 `Catalog::materials` 一致。
    textures: HashMap<String, Vec<usize>>,
    materials: HashMap<String, (Vec<usize>, Vec<usize>)>,
    items: HashMap<usize, Vec<usize>>,
    troops: HashMap<usize, Vec<usize>>,
    /// 材质的显示名与来源包。
    names: Vec<(String, usize)>,
}

impl Links {
    fn new(c: &Catalog) -> Self {
        let mut links = Self {
            textures: HashMap::new(),
            materials: HashMap::new(),
            items: HashMap::new(),
            troops: HashMap::new(),
            names: vec![],
        };
        for (i, m) in c.materials().enumerate() {
            links.names.push((m.record.name.clone(), m.source));
            let entry = links.materials.entry(m.record.name.to_ascii_lowercase());
            entry.or_default().0.push(i);
            for map in &m.record.maps {
                if !map.is_empty() && !map.eq_ignore_ascii_case("none") {
                    let users = links.textures.entry(crate::key(map)).or_default();
                    if users.last() != Some(&i) {
                        users.push(i);
                    }
                }
            }
        }
        for (i, m) in c.meshes.iter().enumerate() {
            let entry = links
                .materials
                .entry(m.record.material.to_ascii_lowercase());
            entry.or_default().1.push(i);
        }
        for item in &c.roster.items {
            for &mesh in item.models.iter().flat_map(|m| &m.parts) {
                links.items.entry(mesh).or_default().push(item.index);
            }
        }
        for troop in &c.roster.troops {
            for &item in &troop.inventory {
                links.troops.entry(item).or_default().push(troop.index);
            }
        }
        links
    }
}

pub fn users(c: &Catalog, kind: Reference, name: &str) -> Result<Value> {
    let r = &c.roster;
    let links = c.links.get_or_init(|| Links::new(c));
    let mut definitions = BTreeSet::<usize>::new();
    let mut meshes = BTreeSet::new();
    let mut items = BTreeSet::new();
    match kind {
        Reference::Item => {
            items.insert(r.item_id(name)?);
        }
        Reference::Mesh => {
            meshes.extend(r.mesh_parts(name));
            for (i, m) in c.meshes.iter().enumerate() {
                if m.record.name.eq_ignore_ascii_case(name) {
                    meshes.insert(i);
                }
            }
            meshes.extend(
                name.strip_prefix('#')
                    .and_then(|i| i.parse::<usize>().ok())
                    .filter(|&i| i < c.meshes.len() && name == format!("#{i}")),
            );
        }
        Reference::Material => {
            if let Some((known, users)) = links.materials.get(&name.to_ascii_lowercase()) {
                definitions.extend(known);
                meshes.extend(users);
            }
        }
        Reference::Texture => {
            // 序列中的一帧按整个序列查找
            let parent = c.frame_parent(name).map(|i| crate::key(&c.images[i].name));
            for key in [Some(crate::key(name)), parent].into_iter().flatten() {
                definitions.extend(links.textures.get(&key).into_iter().flatten());
            }
            for &i in &definitions {
                let name = links.names[i].0.to_ascii_lowercase();
                meshes.extend(links.materials.get(&name).into_iter().flat_map(|m| &m.1));
            }
        }
    }
    items.extend(meshes.iter().filter_map(|m| links.items.get(m)).flatten());
    let troops: BTreeSet<_> = items
        .iter()
        .filter_map(|i| links.troops.get(i))
        .flatten()
        .collect();
    Ok(json!({
        "materials":definitions.iter().map(|&i| {
            let (name, source) = &links.names[i];
            json!({"index":i,"name":name,"source":c.summary.archives[*source].file})
        }).collect::<Vec<_>>(),
        "meshes":meshes.iter().map(|&i|json!({"index":i,"name":c.meshes[i].record.name})).collect::<Vec<_>>(),
        "items":items.iter().map(|&i|json!({"index":i,"id":r.items[i].id,"name":r.items[i].name})).collect::<Vec<_>>(),
        "troops":troops.iter().map(|&&i|json!({"index":i,"id":r.troops[i].id,"name":r.troops[i].name})).collect::<Vec<_>>()
    }))
}
