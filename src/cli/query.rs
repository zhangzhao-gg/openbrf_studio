/*
 * [INPUT]: Catalog、Roster 与筛选参数
 * [OUTPUT]: 含材质参数的查找结果和明确的网格编号
 * [POS]: 人机共用的命令行查询层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use clap::ValueEnum;
use openbrf_studio::Catalog;
use serde_json::{Value, json};

#[derive(ValueEnum, Clone, Copy)]
pub enum Kind {
    Troops,
    Items,
    Meshes,
    Actions,
    Animations,
    Materials,
    Textures,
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
        Kind::Textures => {
            for (i, t) in c.images.iter().enumerate() {
                let source = t.source.map(|id| c.summary.archives[id].file.as_str());
                if matched(
                    i,
                    &[
                        &t.name,
                        source.unwrap_or(""),
                        t.file.as_deref().unwrap_or(""),
                    ],
                ) {
                    let mut row = json!(t);
                    row["index"] = json!(i);
                    row["source"] = json!(source);
                    result.push(row);
                }
            }
        }
        Kind::Materials => {
            for (i, m) in c.materials().enumerate() {
                let source = &c.summary.archives[m.source];
                if matched(i, &[&m.record.name, &m.record.shader, &source.file])
                    || m.record.maps.iter().any(|v| matched(i, &[v]))
                {
                    result.push(json!({"index":i,"name":m.record.name,"shader":m.record.shader,"flags":m.record.flags,"specular":m.record.specular,"source":source.file,"maps":m.record.maps}));
                }
            }
        }
    }
    result
}

pub fn mesh_id(c: &Catalog, arg: &str, source: Option<&str>, group: bool) -> Result<usize> {
    let mut ids = c.meshes.iter().enumerate().filter(|(i, m)| {
        (arg.strip_prefix('#').unwrap_or(arg).parse::<usize>() == Ok(*i)
            || m.record.name.eq_ignore_ascii_case(arg))
            && source
                .is_none_or(|file| c.summary.archives[m.source].file.eq_ignore_ascii_case(file))
    });
    let (i, first) = ids.next().context("没有匹配的网格")?;
    ensure!(
        ids.all(|(_, m)| group && m.source == first.source),
        "网格重名，请指定 --archive 或网格编号"
    );
    Ok(i)
}
