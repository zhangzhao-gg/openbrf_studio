/*
 * [INPUT]: Catalog、Roster 与筛选参数
 * [OUTPUT]: 可序列化的查找、反向引用和资源检查结果
 * [POS]: 人机共用的命令行查询层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use openbrf_studio::{Catalog, warband::Selection};
use serde_json::{Value, json};
use std::collections::BTreeSet;

#[derive(ValueEnum, Clone, Copy)]
pub enum Kind {
    Troops,
    Items,
    Meshes,
    Actions,
    Animations,
    Materials,
}
#[derive(ValueEnum, Clone, Copy)]
pub enum Reference {
    Item,
    Mesh,
    Material,
    Texture,
}

pub fn list(c: &Catalog, kind: Kind, q: &str) -> Vec<Value> {
    let r = &c.roster;
    let mut result = vec![];
    let q = q.trim().to_lowercase();
    let matched = |i: usize, terms: &[&str]| {
        q.is_empty() || q == format!("#{i}") || terms.iter().any(|v| v.to_lowercase().contains(&q))
    };
    match kind {
        Kind::Troops => {
            for t in &r.troops {
                let faction = r.factions.get(t.faction).map(|f| &f.name);
                if matched(
                    t.index,
                    &[&t.id, &t.name, &t.label, faction.map_or("", String::as_str)],
                ) {
                    result.push(json!({"index":t.index,"id":t.id,"name":t.name,"level":t.level,"faction":faction,"upgrades":t.upgrades}));
                }
            }
        }
        Kind::Items => {
            for it in &r.items {
                if matched(it.index, &[&it.id, &it.name, &it.label])
                    || it.models.iter().any(|m| matched(it.index, &[&m.name]))
                {
                    result.push(json!({"index":it.index,"id":it.id,"name":it.name,"kind":it.kind,"slot":it.slot}));
                }
            }
        }
        Kind::Meshes => {
            for (i, m) in c.meshes.iter().enumerate() {
                let source = &c.summary.archives[m.source];
                if matched(i, &[&m.record.name, &m.record.material, &source.file]) {
                    result.push(json!({"index":i,"name":m.record.name,"material":m.record.material,"source":source.file}));
                }
            }
        }
        Kind::Animations => {
            for (i, a) in c.animations.iter().enumerate() {
                if matched(i, &[&a.record.name]) {
                    result.push(json!({"index":i,"name":a.record.name,"bones":a.record.bones,"source":c.summary.archives[a.source].file}));
                }
            }
        }
        Kind::Actions => {
            for (i, a) in r.actions.iter().enumerate() {
                if matched(i, &[&a.name]) || a.variants.iter().any(|v| matched(i, &[&v.animation]))
                {
                    result.push(json!({"index":i,"name":a.name,"variants":a.variants}));
                }
            }
        }
        Kind::Materials => {
            for (i, m) in c.materials().enumerate() {
                let source = &c.summary.archives[m.source];
                if matched(i, &[&m.record.name, &m.record.shader, &source.file])
                    || m.record.maps.iter().any(|v| matched(i, &[v]))
                {
                    result.push(json!({"index":i,"name":m.record.name,"shader":m.record.shader,"source":source.file,"maps":m.record.maps}));
                }
            }
        }
    }
    result
}

pub fn mesh_id(c: &Catalog, arg: &str, source: Option<&str>) -> Result<usize> {
    let mut ids = c.meshes.iter().enumerate().filter(|(i, m)| {
        (arg.strip_prefix('#').unwrap_or(arg).parse::<usize>() == Ok(*i)
            || m.record.name.eq_ignore_ascii_case(arg))
            && source
                .is_none_or(|file| c.summary.archives[m.source].file.eq_ignore_ascii_case(file))
    });
    let (i, _) = ids.next().context("没有匹配的网格")?;
    ensure!(
        ids.next().is_none(),
        "网格重名，请指定 --archive 或网格编号"
    );
    Ok(i)
}

pub fn users(c: &Catalog, kind: Reference, name: &str) -> Result<Value> {
    let r = &c.roster;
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
            let norm = |name: &str| {
                name.to_ascii_lowercase()
                    .trim_end_matches(".dds")
                    .to_owned()
            };
            if matches!(kind, Reference::Material) {
                materials.insert(name.to_ascii_lowercase());
            } else {
                for m in c.materials() {
                    if m.record.maps.iter().any(|t| norm(t) == norm(name)) {
                        materials.insert(m.record.name.to_ascii_lowercase());
                    }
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
        "meshes":meshes.iter().map(|&i|json!({"index":i,"name":c.meshes[i].record.name})).collect::<Vec<_>>(),
        "items":items.iter().map(|&i|json!({"index":i,"id":r.items[i].id,"name":r.items[i].name})).collect::<Vec<_>>(),
        "troops":troops.iter().map(|&i|json!({"index":i,"id":r.troops[i].id,"name":r.troops[i].name})).collect::<Vec<_>>()
    }))
}

pub fn check(c: &Catalog, deep: bool) -> Result<Value> {
    let mut issues: Vec<Value> = vec![];
    let mut empty = 0;
    let mut absent = 0;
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
            empty += 1;
        }
        let t = c.trace(i)?;
        if t.materials.is_empty() {
            absent += 1;
        }
        if let Some(material) = t.materials.first() {
            for map in &material.maps {
                if map.file.is_none() {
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
    if deep {
        for i in 0..c.animations.len() {
            if let Err(e) = c.clip(i) {
                issues.push(json!({"type":"animation","index":i,"error":e.to_string()}));
            }
        }
    }
    Ok(
        json!({"missing_packages":c.summary.missing,"warnings":c.summary.warnings,"deep":deep,
        "mesh_count":c.meshes.len(),"empty_meshes":empty,"unresolved_material_references":absent,
        "animation_count":c.animations.len(),"issue_count":issues.len(),"issues":issues}),
    )
}
