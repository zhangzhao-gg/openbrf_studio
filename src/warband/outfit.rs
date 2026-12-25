/*
 * [INPUT]: Roster 的物品、皮肤和装备列表
 * [OUTPUT]: 无试穿模型、装备组合、部件和可复查的预览选择
 * [POS]: 战团角色与物品预览的公共层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::face::FaceCode;
use super::{Item, Roster, Skin, Troop};
use crate::Catalog;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, Debug, Default, Clone, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Selection {
    pub troop: Option<usize>,
    pub item: Option<usize>,
    pub wearer: Option<usize>,
    pub bare: Option<bool>,
    pub skin: Option<usize>,
    pub seed: u32,
    pub face: u8,
    pub hand: String,
    pub overrides: BTreeMap<String, Option<usize>>,
}

#[derive(Serialize, Debug)]
pub struct Part {
    pub mesh: usize,
    pub slot: &'static str,
    pub item: Option<usize>,
    pub bone: Option<&'static str>,
    pub frame: u32,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blend: Vec<(u32, f32)>,
    pub mirror: bool,
    pub material: Option<String>,
    pub tint: Option<u32>,
    pub carry: u8,
    pub length: f32,
}

#[derive(Serialize, Debug, Default)]
pub struct Outfit {
    pub bare: bool,
    pub choices: BTreeMap<&'static str, Vec<usize>>,
    pub worn: BTreeMap<&'static str, usize>,
    pub parts: Vec<Part>,
    pub hand: &'static str,
    pub skin: usize,
    pub skeleton: Option<usize>,
    pub scale: f32,
    pub warnings: Vec<String>,
}

const SLOTS: [&str; 9] = [
    "head", "body", "hands", "feet", "melee", "ranged", "ammo", "shield", "horse",
];

fn pick(values: &[usize], seed: u32, slot: usize) -> usize {
    if seed == 0 {
        return values[0];
    }
    // 预览只使用确定性抽样，不模拟引擎随机数序列。
    let mut x = seed.wrapping_add((slot as u32).wrapping_mul(0x9e3779b9));
    x = (x ^ (x >> 16)).wrapping_mul(0x7feb352d);
    x = (x ^ (x >> 15)).wrapping_mul(0x846ca68b);
    values[(x ^ (x >> 16)) as usize % values.len()]
}

impl Selection {
    fn choose(&self, r: &Roster, troop: Option<&Troop>, item: Option<&Item>) -> Result<Outfit> {
        ensure!(self.face <= 1, "脸型只能选择 0 或 1");
        let skin = self.skin.or(troop.map(|t| t.skin)).unwrap_or(0);
        let mut out = Outfit {
            skin,
            scale: 1.,
            ..Default::default()
        };
        for &id in troop.into_iter().flat_map(|t| &t.inventory) {
            let Some(it) = r.items.get(id) else {
                out.warnings.push(format!("物品编号 {id} 超出范围"));
                continue;
            };
            out.choices.entry(it.slot).or_default().push(id);
        }
        for (i, &slot) in SLOTS.iter().enumerate() {
            if let Some(ids) = out.choices.get(slot) {
                out.worn.insert(slot, pick(ids, self.seed, i));
            }
        }
        if let Some(it) = item {
            out.worn.insert(it.slot, it.index);
        }
        for (slot, id) in &self.overrides {
            ensure!(SLOTS.contains(&slot.as_str()), "未知装备槽 {slot}");
            out.worn.remove(slot.as_str());
            if let Some(id) = id {
                let it = r.items.get(*id).context("替换物品超出范围")?;
                ensure!(it.slot == slot, "{} 不属于 {slot} 槽", it.name);
                out.worn.insert(it.slot, *id);
            }
        }
        out.hand = match self.hand.as_str() {
            "auto" | "" if item.is_some_and(|it| it.slot == "melee") => "melee",
            "auto" | "" if item.is_some_and(|it| it.slot == "shield") => "melee",
            "auto" | "" if out.worn.contains_key("ranged") => "ranged",
            "auto" | "" if out.worn.contains_key("melee") => "melee",
            "ranged" => "ranged",
            "melee" => "melee",
            "" | "auto" | "none" => "none",
            _ => anyhow::bail!("手持模式仅支持 auto、ranged、melee、none"),
        };
        Ok(out)
    }
}

impl Catalog {
    pub fn outfit(&self, s: &Selection) -> Result<Outfit> {
        let r = &self.roster;
        ensure!(
            s.troop.is_some() ^ s.item.is_some(),
            "必须选择一个兵种或一件物品"
        );
        ensure!(
            s.wearer.is_none() || s.item.is_some(),
            "试穿者仅用于单件装备预览"
        );
        let troop = s
            .troop
            .or(s.wearer)
            .map(|i| r.troops.get(i).context("兵种编号无效"))
            .transpose()?;
        let item = s
            .item
            .map(|i| r.items.get(i).context("物品编号无效"))
            .transpose()?;
        if s.bare
            .unwrap_or_else(|| item.is_some_and(|i| i.slot == "other") && s.wearer.is_none())
        {
            ensure!(
                s.wearer.is_none() && s.overrides.is_empty(),
                "无试穿不能指定试穿者或换装"
            );
            let item = item.context("无试穿只适用于物品")?;
            let mut out = Outfit {
                bare: true,
                scale: 1.,
                ..Default::default()
            };
            let mut builder = Builder {
                catalog: self,
                out: &mut out,
            };
            if let Some(m) = item
                .model("default")
                .filter(|m| !m.parts.is_empty())
                .or_else(|| item.models.iter().find(|m| !m.parts.is_empty()))
            {
                let style = Style {
                    item: Some(item),
                    ..Default::default()
                };
                if matches!(item.slot, "hands" | "feet") && item.flags & 0xf00 != 0xf00 {
                    builder.pair(item.slot, &m.name, style)
                } else {
                    builder.add(item.slot, &m.name, style)
                }
            } else {
                out.warnings.push(format!("{} 没有可显示的模型", item.name));
            }
            return Ok(out);
        }
        let mut out = s.choose(r, troop, item)?;
        let skin = r.skins.get(out.skin);
        let skeleton = skin.map_or("skel_human", |s| s.skeleton.as_str());
        out.skeleton = self
            .skeletons
            .iter()
            .position(|e| e.record.name.eq_ignore_ascii_case(skeleton));
        if out.skeleton.is_none() {
            out.warnings.push(format!("缺少骨架 {skeleton}"));
        }
        let mut builder = Builder {
            catalog: self,
            out: &mut out,
        };
        if let Some(skin) = skin {
            builder.out.scale = skin.scale;
            let key = troop.and_then(|t| FaceCode::parse(&t.face[s.face as usize]));
            builder.base(skin, key);
        } else {
            builder.out.warnings.push("没有对应皮肤，只显示装备".into());
        }
        for (slot, id) in builder.out.worn.clone() {
            builder.equip(slot, &r.items[id]);
        }
        Ok(out)
    }
}
struct Builder<'a> {
    catalog: &'a Catalog,
    out: &'a mut Outfit,
}

#[derive(Default, Clone, Copy)]
struct Style<'a> {
    item: Option<&'a Item>,
    bone: Option<&'static str>,
    material: Option<&'a str>,
    tint: Option<u32>,
    symmetric: bool,
    face: Option<FaceCode>,
    carried: bool,
}

impl Builder<'_> {
    fn add(&mut self, slot: &'static str, name: &str, style: Style<'_>) {
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            return;
        }
        let parts = self.catalog.roster.mesh_parts(name);
        if parts.is_empty() {
            self.out.warnings.push(format!("找不到模型 {name}"));
        }
        for &id in parts {
            let m = &self.catalog.meshes[id].record;
            let half = m
                .bounds
                .as_ref()
                .is_some_and(|b| b.min[0] > -0.001 || b.max[0] < 0.001);
            let bone = if m.bones > 0 { None } else { style.bone };
            let left = self
                .out
                .worn
                .get(self.out.hand)
                .is_some_and(|id| matches!(self.catalog.roster.items[*id].kind, 8 | 9));
            let time = match slot {
                "hands" if left && bone == Some("hand.L") => 20,
                "hands" if left && bone == Some("hand.R") => 0,
                "hands" if self.out.worn.contains_key(self.out.hand) && bone == Some("hand.R") => {
                    20
                }
                "body" | "feet" => self
                    .catalog
                    .roster
                    .skins
                    .get(self.out.skin)
                    .map_or(0, |s| (s.flags & 7) as i32 * 10),
                _ => 0,
            };
            let frame = if time == 0 {
                0
            } else {
                m.times
                    .iter()
                    .position(|&t| t == time)
                    .map_or(0, |i| i as u32 + 1)
            };
            self.out.parts.push(Part {
                mesh: id,
                slot,
                item: style.item.map(|it| it.index),
                bone,
                frame,
                blend: style
                    .face
                    .zip(self.catalog.roster.skins.get(self.out.skin))
                    .map_or_else(Vec::new, |(code, skin)| code.blend(skin, &m.times)),
                mirror: style.symmetric && half,
                material: style.material.map(String::from),
                tint: style.tint,
                carry: style
                    .item
                    .filter(|_| style.carried)
                    .map_or(0, |it| it.carry),
                length: style.item.map_or(0., |it| it.length as f32 / 100.),
            });
        }
    }
    fn pair(&mut self, slot: &'static str, name: &str, style: Style<'_>) {
        let (left, right) = if slot == "hands" {
            ("hand.L", "hand.R")
        } else {
            ("calf.L", "calf.R")
        };
        if !name.to_ascii_lowercase().ends_with('l') {
            self.add(slot, name, style);
            return;
        }
        self.add(
            slot,
            name,
            Style {
                bone: Some(left),
                ..style
            },
        );
        let other = format!("{}R", &name[..name.len() - 1]);
        self.add(
            slot,
            &other,
            Style {
                bone: Some(right),
                ..style
            },
        );
    }
    fn flags(&self, slot: &str) -> u64 {
        self.out
            .worn
            .get(slot)
            .map_or(0, |&i| self.catalog.roster.items[i].flags)
    }
    fn base(&mut self, skin: &Skin, code: Option<FaceCode>) {
        let key = code.unwrap_or_default();
        let face = skin.faces.get(key.face()).or(skin.faces.first());
        let body = self.flags("body");
        let head = self.flags("head");
        let hands = self.flags("hands");
        let base = Style {
            tint: face.map(|f| f.tint),
            ..Default::default()
        };
        if body == 0 || body & (1 << 40) != 0 {
            self.add("body", &skin.body, base);
        }
        if self.flags("feet") == 0 && body & (1 << 24) == 0 {
            self.pair("feet", &skin.calf, base);
        }
        if hands == 0 {
            self.pair("hands", &skin.hand, base);
        }
        if hands & (1 << 41) != 0 {
            self.add(
                "hands",
                &skin.hand,
                Style {
                    bone: Some("hand.L"),
                    ..base
                },
            );
        }
        if hands & (1 << 42) != 0 && skin.hand.to_ascii_lowercase().ends_with('l') {
            self.add(
                "hands",
                &format!("{}R", &skin.hand[..skin.hand.len() - 1]),
                Style {
                    bone: Some("hand.R"),
                    ..base
                },
            );
        }
        if head & (1 << 31) != 0 {
            return;
        }
        let face_style = Style {
            bone: Some("head"),
            material: face.map(|f| f.material.as_str()),
            symmetric: true,
            ..Default::default()
        };
        self.add(
            "face",
            &skin.head,
            Style {
                face: code,
                ..face_style
            },
        );
        let tint = face.and_then(|f| key.hair_tint(&f.colors));
        let hair = Style {
            tint,
            material: face.and_then(|f| f.hairs.first().map(String::as_str)),
            ..face_style
        };
        if (head == 0 || head & (1 << 24) != 0)
            && body & (1 << 39) == 0
            && let Some(name) = key.hair(skin)
        {
            self.add("hair", name, hair);
        }
        if head & (1 << 36) == 0
            && let Some(name) = key.beard(skin)
        {
            self.add(
                "beard",
                name,
                Style {
                    material: skin.beard_materials.first().map(String::as_str),
                    ..hair
                },
            );
        }
    }
    fn equip(&mut self, slot: &'static str, item: &Item) {
        let carried = match slot {
            "melee" | "ranged" => slot != self.out.hand,
            "ammo" => true,
            "shield" => self.out.hand != "melee",
            _ => false,
        };
        if carried && item.carry == 0 {
            return;
        }
        let style = Style {
            item: Some(item),
            carried,
            ..Default::default()
        };
        let Some(model) = item
            .model(if carried { "carry" } else { "default" })
            .or_else(|| item.model("default"))
        else {
            self.out
                .warnings
                .push(format!("{} 没有可用模型", item.name));
            return;
        };
        if matches!(slot, "feet" | "hands") && item.flags & 0xf00 != 0xf00 {
            self.pair(slot, &model.name, style);
            return;
        }
        let bone = match ((item.flags >> 8) & 15, slot) {
            (15, _) => None,
            (1, _) => Some("item.L"),
            (2, _) => Some("item.R"),
            (3, _) => Some("forearm.L"),
            (_, "head") => Some("head"),
            (_, "shield") => Some("forearm.L"),
            (_, "ranged") if matches!(item.kind, 8 | 9) => Some("item.L"),
            (_, "melee" | "ranged") => Some("item.R"),
            _ => None,
        };
        self.add(slot, &model.name, Style { bone, ..style });
        if !carried
            && item.capabilities & (1 << 35) != 0
            && let Some(sheath) = item.model("carry")
        {
            self.add(
                slot,
                &sheath.name,
                Style {
                    carried: true,
                    ..style
                },
            );
        }
    }
}
#[test]
fn pick_is_repeatable_and_starts_with_first() {
    assert_eq!(pick(&[21, 32], 0, 3), 21);
    assert_eq!(pick(&[21, 32], 55, 3), pick(&[21, 32], 55, 3));
    assert!((1..20).any(|s| pick(&[21, 32], s, 3) == 32));
}
