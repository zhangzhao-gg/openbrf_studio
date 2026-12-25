/*
 * [INPUT]: 战团编译表和 languages/cns 中的名称
 * [OUTPUT]: Item、Troop、Faction 与原始编号
 * [POS]: warband 的文本导入层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::parallel;
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::HashMap, path::Path, str::FromStr};

pub(super) fn read(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path)?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(s) => s.trim_start_matches('\u{feff}').to_owned(),
        Err(_) => encoding_rs::WINDOWS_1252.decode(&bytes).0.into_owned(),
    };
    Ok(text)
}

struct Names(HashMap<String, String>);
impl Names {
    fn load(root: &Path, table: &str) -> Self {
        let path = root.join("languages/cns").join(format!("{table}.csv"));
        let data = read(&path).unwrap_or_default();
        Self(
            data.lines()
                .filter_map(|line| {
                    let (id, label) = line.split_once('|')?;
                    let label = label.trim();
                    if label.is_empty() {
                        return None;
                    }
                    // 游戏中文包常在汉字间加空格，拉丁文字保留词间空格。
                    let mut out = String::new();
                    let mut last = None;
                    for word in label.split_whitespace() {
                        if let Some(prev) = last
                            && (prev || word.is_ascii())
                        {
                            out.push(' ');
                        }
                        out.push_str(word);
                        last = Some(word.is_ascii());
                    }
                    Some((id.to_ascii_lowercase(), out))
                })
                .collect(),
        )
    }

    fn name(&self, id: &str, fallback: &str) -> String {
        self.0
            .get(&id.to_ascii_lowercase())
            .cloned()
            .unwrap_or_else(|| fallback.replace('_', " "))
    }
}

#[derive(Serialize, Debug)]
pub struct Model {
    pub name: String,
    pub role: &'static str,
    pub modifier: String,
    pub parts: Vec<usize>,
}

#[derive(Serialize, Debug)]
pub struct Item {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub label: String,
    pub models: Vec<Model>,
    pub kind: u8,
    pub slot: &'static str,
    #[serde(serialize_with = "hex")]
    pub flags: u64,
    #[serde(serialize_with = "hex")]
    pub capabilities: u64,
    pub carry: u8,
    pub price: i64,
    pub length: i32,
    pub armor: [i32; 3],
    pub weight: f32,
    pub difficulty: i32,
}

fn hex<S: serde::Serializer>(value: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("{value:#x}"))
}
impl Item {
    pub fn model(&self, role: &str) -> Option<&Model> {
        self.models
            .iter()
            .find(|m| m.role == role && m.modifier == "0x0")
            .or_else(|| self.models.iter().find(|m| m.role == role))
    }
}

#[derive(Serialize, Debug)]
pub struct Troop {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub label: String,
    pub flags: u32,
    pub skin: usize,
    pub faction: usize,
    pub level: i32,
    pub upgrades: Vec<usize>,
    pub inventory: Vec<usize>,
    pub guaranteed: Vec<&'static str>,
    pub face: [String; 2],
}

#[derive(Serialize, Debug)]
pub struct Faction {
    pub index: usize,
    pub id: String,
    pub name: String,
    pub color: String,
}
pub fn slot(kind: u8) -> &'static str {
    match kind {
        1 => "horse",
        2..=4 => "melee",
        5 | 6 | 18 => "ammo",
        7 => "shield",
        8..=10 | 16 | 17 => "ranged",
        12 => "head",
        13 => "body",
        14 => "feet",
        15 => "hands",
        _ => "other",
    }
}

fn field<'a>(row: &[&'a str], i: usize) -> Result<&'a str> {
    row.get(i)
        .copied()
        .with_context(|| format!("缺少第 {} 列", i + 1))
}

fn num<T: FromStr>(row: &[&str], i: usize) -> Result<T> {
    let value = field(row, i)?;
    value
        .parse()
        .ok()
        .with_context(|| format!("第 {} 列数值异常 {value}", i + 1))
}

fn unsigned(s: &str) -> Result<u64> {
    if s.starts_with('-') {
        Ok(s.parse::<i64>()? as u64)
    } else {
        Ok(s.parse()?)
    }
}

fn count(text: &str, header: &str) -> Result<usize> {
    let mut lines = text.lines();
    ensure!(
        lines.next().is_some_and(|s| s.trim() == header),
        "需要 {header}"
    );
    Ok(lines.next().context("缺少记录总数")?.trim().parse()?)
}

fn item(row: &[&str], names: &Names, index: usize) -> Result<Item> {
    let id = field(row, 0)?;
    let label = field(row, 1)?.replace('_', " ");
    let n: usize = num(row, 3)?;
    ensure!(n <= row.len() / 2, "物品模型数量异常");
    let mut models = Vec::new();
    for i in 0..n {
        let name = field(row, 4 + 2 * i)?.to_owned();
        let value = unsigned(field(row, 5 + 2 * i)?)?;
        let role = match value >> 60 {
            0 => "default",
            1 => "inventory",
            2 => "projectile",
            3 => "carry",
            _ => "unknown",
        };
        models.push(Model {
            name,
            role,
            modifier: format!("{:#x}", value & 0x0fff_ffff_ffff_ffff),
            parts: vec![],
        });
    }
    let data = row.get(4 + 2 * n..).context("物品数据缺失")?;
    let flags = unsigned(field(data, 0)?)?;
    let kind = flags as u8;
    let capabilities = unsigned(field(data, 1)?)?;
    let weight: f32 = num(data, 4)?;
    ensure!(weight.is_finite(), "重量异常");
    Ok(Item {
        index,
        id: id.into(),
        name: names.name(id, &label),
        label,
        models,
        kind,
        slot: slot(kind),
        flags,
        capabilities,
        carry: ((capabilities >> 28) & 127) as u8,
        price: num(data, 2)?,
        length: num(data, 13)?,
        weight,
        armor: [num(data, 6)?, num(data, 7)?, num(data, 8)?],
        difficulty: num(data, 9)?,
    })
}

pub(super) fn items(root: &Path) -> Result<Vec<Item>> {
    let names = Names::load(root, "item_kinds");
    let text = read(&root.join("item_kinds1.txt"))?;
    let n = count(&text, "itemsfile version 3")?;
    let mut items = vec![];
    for (line, s) in text
        .lines()
        .enumerate()
        .filter(|(_, s)| s.trim_start().starts_with("itm_"))
    {
        let row: Vec<_> = s.split_ascii_whitespace().collect();
        items.push(item(&row, &names, items.len()).with_context(|| format!("第 {} 行", line + 1))?);
    }
    ensure!(items.len() == n, "应有 {n} 件物品，读到 {} 件", items.len());
    Ok(items)
}

fn troop(rows: &[&str], names: &Names, index: usize) -> Result<Troop> {
    let row: Vec<_> = rows[0].split_ascii_whitespace().collect();
    let id = field(&row, 0)?;
    let label = field(&row, 1)?.replace('_', " ");
    let flags = unsigned(field(&row, 4)?)? as u32;
    let upgrades = [num::<i32>(&row, 8)?, num(&row, 9)?]
        .into_iter()
        .filter(|i| *i > 0)
        .map(|i| i as usize)
        .collect();
    let equipment = rows[1].split_ascii_whitespace().collect::<Vec<_>>();
    ensure!(equipment.len() % 2 == 0, "库存数值不成对");
    let mut inventory = vec![];
    for pair in equipment.as_chunks::<2>().0 {
        let id = pair[0].parse::<i32>()?;
        if id >= 0 {
            inventory.push(id as usize);
        }
    }
    let level = rows[2]
        .split_ascii_whitespace()
        .nth(4)
        .context("缺少等级")?
        .parse()?;
    let guaranteed = ["feet", "body", "head", "hands", "horse", "shield", "ranged"]
        .into_iter()
        .enumerate()
        .filter_map(|(i, s)| (flags & (1 << (20 + i)) != 0).then_some(s))
        .collect();
    let keys = rows[5]
        .split_ascii_whitespace()
        .map(unsigned)
        .collect::<Result<Vec<_>>>()?;
    ensure!(keys.len() == 8, "面部参数应为两组四段数字");
    let face = std::array::from_fn(|i| {
        keys[i * 4..i * 4 + 4]
            .iter()
            .map(|v| format!("{v:016x}"))
            .collect()
    });
    Ok(Troop {
        index,
        id: id.into(),
        name: names.name(id, &label),
        label,
        flags,
        skin: (flags & 15) as usize,
        faction: num(&row, 7)?,
        level,
        upgrades,
        inventory,
        guaranteed,
        face,
    })
}

pub(super) fn troops(root: &Path) -> Result<Vec<Troop>> {
    let names = Names::load(root, "troops");
    let text = read(&root.join("troops.txt"))?;
    let n = count(&text, "troopsfile version 2")?;
    let lines: Vec<_> = text
        .lines()
        .skip(2)
        .filter(|l| !l.trim().is_empty())
        .collect();
    ensure!(
        lines.len() % 6 == 0 && lines.len() / 6 == n,
        "兵种记录应为 {n} 组，每组 6 行，实际 {} 行",
        lines.len()
    );
    let records: Vec<_> = lines.as_chunks::<6>().0.iter().enumerate().collect();
    parallel::map(&records, |(i, rows)| {
        troop(rows.as_slice(), &names, *i).with_context(|| format!("第 {i} 号兵种"))
    })
    .into_iter()
    .collect()
}

pub(super) fn factions(root: &Path) -> Result<Vec<Faction>> {
    let names = Names::load(root, "factions");
    let text = read(&root.join("factions.txt"))?;
    let n = count(&text, "factionsfile version 1")?;
    let mut factions = vec![];
    // 战团会把上一阵营的称号信息和下一个阵营头部写在同一行。
    for line in text.lines().skip(2) {
        let row = line.split_ascii_whitespace().collect::<Vec<_>>();
        let Some(i) = row.iter().position(|s| s.starts_with("fac_")) else {
            continue;
        };
        let id = row[i];
        let color = unsigned(field(&row, i + 3)?)?;
        factions.push(Faction {
            index: factions.len(),
            id: id.into(),
            name: names.name(id, field(&row, i + 1)?),
            color: format!("#{:06x}", color & 0xff_ffff),
        });
    }
    ensure!(factions.len() == n, "阵营总数与声明不符");
    Ok(factions)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn item_roles_preserve_large_flags() {
        let row = "itm_test A A 2 blade 0 sheath 3458764513820540928 3 9223372045713145856 15 0 1.5 1 0 0 0 0 0 0 0 81 0 0 0";
        let it = item(
            &row.split_whitespace().collect::<Vec<_>>(),
            &Names(HashMap::new()),
            5,
        )
        .unwrap();
        assert_eq!(it.model("carry").unwrap().name, "sheath");
        assert_eq!(it.carry, 33);
        assert_eq!(it.length, 81);
    }
    #[test]
    fn repeated_items_and_guarantees_survive() {
        let rows = [
            "trp_a ABC As 0 4194305 0 0 4 9 0",
            "1 0 1 0 -1 0",
            "1 2 3 4 5",
            "0",
            "0",
            "0 0 0 0 0 0 0 0",
        ];
        let t = troop(&rows, &Names(HashMap::new()), 0).unwrap();
        assert_eq!(t.inventory, [1, 1]);
        assert_eq!(t.guaranteed, ["head"]);
        assert_eq!(t.upgrades, [9]);
        assert_eq!(t.skin, 1);
    }
}
