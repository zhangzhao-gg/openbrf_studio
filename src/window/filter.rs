/*
 * [INPUT]: 资源库、页面、来源范围、资源包或阵营、关键词
 * [OUTPUT]: 列表要显示的记录编号与名称
 * [POS]: 左栏的筛选规则
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::words::tr;
use crate::Catalog;
use std::collections::BTreeSet;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Page {
    Mesh,
    Material,
    Texture,
    Item,
    Troop,
}

impl Page {
    pub fn is_asset(self) -> bool {
        matches!(self, Self::Mesh | Self::Material | Self::Texture)
    }
    pub fn key(self) -> &'static str {
        match self {
            Self::Mesh => "mesh",
            Self::Material => "material",
            Self::Texture => "texture",
            Self::Item => "item",
            Self::Troop => "troop",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            Self::Mesh => tr().common.mesh,
            Self::Material => tr().common.material,
            Self::Texture => tr().common.texture,
            Self::Item => tr().common.item,
            Self::Troop => tr().common.troop,
        }
    }
}

/// 来源、装备大类或兵种类别。
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Scope {
    #[default]
    All,
    Mod,
    Base,
    Weapon,
    Armor,
    Soldier,
    Hero,
}

pub fn scopes(page: Page) -> Vec<(Scope, &'static str)> {
    match page {
        Page::Mesh | Page::Material | Page::Texture => vec![
            (Scope::Mod, tr().common.module),
            (Scope::Base, tr().common.base),
            (Scope::All, tr().common.all),
        ],
        Page::Item => vec![
            (Scope::All, tr().common.all),
            (Scope::Weapon, tr().filter.weapon),
            (Scope::Armor, tr().filter.armor),
        ],
        Page::Troop => vec![
            (Scope::Soldier, tr().filter.soldier),
            (Scope::Hero, tr().filter.hero),
            (Scope::All, tr().common.all),
        ],
    }
}

/// 物品类型的名称，编号与 `item_kinds1.txt` 一致。
pub fn kind_name(kind: u8) -> &'static str {
    tr().filter
        .kinds
        .get(usize::from(kind))
        .copied()
        .unwrap_or(tr().common.other)
}

pub fn slot_name(slot: &str) -> &'static str {
    match slot {
        "head" => tr().filter.head,
        "body" => tr().filter.body,
        "hands" => tr().filter.hands,
        "feet" => tr().filter.feet,
        "melee" => tr().filter.melee,
        "ranged" => tr().filter.ranged,
        "ammo" => tr().filter.ammo,
        "shield" => tr().filter.shield,
        "horse" => tr().filter.horse,
        "face" => tr().filter.face,
        "hair" => tr().filter.hair,
        "beard" => tr().filter.beard,
        _ => tr().common.other,
    }
}

/// 名称以 `.lod2` 或 `.lod2.1` 结尾。
pub fn is_lod(name: &str) -> bool {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let name = name.to_ascii_lowercase();
    name.rsplit_once(".lod").is_some_and(|(_, tail)| {
        let (level, part) = tail.split_once('.').unwrap_or((tail, "0"));
        digits(level) && digits(part)
    })
}

/// 没有关联任何资源包的贴图所在的分组。
const LOOSE: i64 = -1;
const HERO: u32 = 0x10;

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Filter {
    pub scope: Scope,
    /// 资源包、阵营或物品类型的编号。
    pub group: Option<i64>,
    pub query: String,
    pub lod: bool,
}

struct Record<'a> {
    scope: Scope,
    group: i64,
    lod: bool,
    text: Vec<&'a str>,
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect()
}

fn origin(name: &str) -> Scope {
    if name == "base" {
        Scope::Base
    } else {
        Scope::Mod
    }
}

/// 一页的全部记录，按编号顺序。
fn records(c: &Catalog, page: Page) -> Vec<Record<'_>> {
    let archive = |source: usize| &c.summary.archives[source];
    match page {
        Page::Mesh => c
            .meshes
            .iter()
            .map(|m| {
                let a = archive(m.source);
                Record {
                    scope: origin(a.origin),
                    group: m.source as i64,
                    lod: is_lod(&m.record.name),
                    text: vec![&m.record.name, &m.record.material, &a.file],
                }
            })
            .collect(),
        Page::Material => c
            .materials()
            .map(|m| {
                let a = archive(m.source);
                let mut text = vec![&*m.record.name, &*m.record.shader, &*a.file];
                text.extend(m.record.maps.iter().map(String::as_str));
                Record {
                    scope: origin(a.origin),
                    group: m.source as i64,
                    lod: false,
                    text,
                }
            })
            .collect(),
        Page::Texture => c
            .images
            .iter()
            .map(|t| {
                let mut text = vec![&*t.name];
                text.extend(t.file.as_deref());
                text.extend(t.source.map(|s| &*archive(s).file));
                Record {
                    scope: origin(t.origin),
                    group: t.source.map_or(LOOSE, |s| s as i64),
                    lod: false,
                    text,
                }
            })
            .collect(),
        Page::Item => c
            .roster
            .items
            .iter()
            .map(|it| {
                let mut text = vec![&*it.id, &*it.label, &*it.name, kind_name(it.kind)];
                text.extend(it.models.iter().map(|m| &*m.name));
                Record {
                    scope: match (it.slot, it.kind) {
                        ("melee" | "ranged" | "ammo" | "shield", _) => Scope::Weapon,
                        (_, 12..=15) => Scope::Armor,
                        _ => Scope::All,
                    },
                    group: it.kind.into(),
                    lod: false,
                    text,
                }
            })
            .collect(),
        Page::Troop => c
            .roster
            .troops
            .iter()
            .map(|t| {
                let mut text = vec![&*t.id, &*t.label, &*t.name];
                text.extend(c.roster.factions.get(t.faction).map(|f| &*f.name));
                Record {
                    scope: if t.flags & HERO != 0 {
                        Scope::Hero
                    } else {
                        Scope::Soldier
                    },
                    group: t.faction as i64,
                    lod: false,
                    text,
                }
            })
            .collect(),
    }
}

impl Filter {
    /// 第一次进入页面时的条件。没有模组资源时直接看全部。
    pub fn starting(c: &Catalog, page: Page) -> Self {
        let scope = match page {
            Page::Item => Scope::All,
            Page::Troop => Scope::Soldier,
            _ => Scope::Mod,
        };
        let some = records(c, page).iter().any(|r| r.scope == scope);
        Self {
            scope: if some { scope } else { Scope::All },
            ..Self::default()
        }
    }

    /// 能看到这条记录的条件。
    pub fn showing(c: &Catalog, page: Page, id: usize) -> Self {
        let troop = c.roster.troops.get(id).filter(|_| page == Page::Troop);
        Self {
            scope: match troop.map(|t| t.flags & HERO != 0) {
                Some(true) => Scope::Hero,
                Some(false) => Scope::Soldier,
                None => Scope::All,
            },
            lod: page == Page::Mesh && is_lod(&c.meshes[id].record.name),
            ..Self::default()
        }
    }

    /// `#42` 或 `42` 精确匹配编号，其余按名称包含匹配，忽略大小写和空格。
    pub fn rows(&self, c: &Catalog, page: Page) -> Vec<usize> {
        let query = normalize(&self.query);
        let number = query.strip_prefix('#').unwrap_or(&query).parse().ok();
        records(c, page)
            .into_iter()
            .enumerate()
            .filter(|(id, r)| {
                let named = |r: &Record| r.text.iter().any(|t| normalize(t).contains(&query));
                (self.scope == Scope::All || r.scope == self.scope)
                    && self.group.is_none_or(|g| g == r.group)
                    && (self.lod || !r.lod || number == Some(*id))
                    && (query.is_empty() || number == Some(*id) || named(r))
            })
            .map(|(id, _)| id)
            .collect()
    }

    pub fn keeps_source(&self, c: &Catalog, source: usize) -> bool {
        (self.scope == Scope::All || self.scope == origin(c.summary.archives[source].origin))
            && self.group.is_none_or(|g| g == source as i64)
    }

    /// 当前范围内可选的资源包、阵营或物品类型。
    pub fn groups(&self, c: &Catalog, page: Page) -> Vec<(i64, String)> {
        let found: BTreeSet<i64> = records(c, page)
            .iter()
            .filter(|r| self.scope == Scope::All || r.scope == self.scope)
            .map(|r| r.group)
            .collect();
        found
            .into_iter()
            .map(|g| {
                let at = usize::try_from(g).ok();
                let name = match page {
                    _ if g == LOOSE => Some(tr().common.loose_file.to_owned()),
                    Page::Item => u8::try_from(g).ok().map(|k| kind_name(k).to_owned()),
                    Page::Troop => at
                        .and_then(|i| c.roster.factions.get(i))
                        .map(|f| f.name.clone()),
                    _ => at.map(|i| c.summary.archives[i].file.clone()),
                };
                (g, name.unwrap_or_else(|| tr().filter.unassigned.into()))
            })
            .collect()
    }
}

pub fn count(c: &Catalog, page: Page) -> usize {
    match page {
        Page::Mesh => c.meshes.len(),
        Page::Material => c.summary.material_count,
        Page::Texture => c.images.len(),
        Page::Item => c.roster.items.len(),
        Page::Troop => c.roster.troops.len(),
    }
}

/// 编号在当前资源库中存在。外部传入或重新扫描前的编号可能已经失效。
pub fn exists(c: &Catalog, page: Page, id: usize) -> bool {
    id < count(c, page)
}

pub fn name(c: &Catalog, page: Page, id: usize) -> Option<String> {
    Some(match page {
        Page::Mesh => c.meshes.get(id)?.record.name.clone(),
        Page::Material => c.materials().nth(id)?.record.name.clone(),
        Page::Texture => c.images.get(id)?.name.clone(),
        Page::Item => c.roster.items.get(id)?.name.clone(),
        Page::Troop => c.roster.troops.get(id)?.name.clone(),
    })
}

/// 打开 MOD 后先展示的兵种：非英雄、穿戴较全。兵种表开头通常是玩家和占位记录。
pub fn example(c: &Catalog) -> Option<usize> {
    if c.skeletons.is_empty() {
        return None;
    }
    let r = &c.roster;
    let has = |t: &crate::warband::Troop, test: &dyn Fn(&crate::warband::Item) -> bool| {
        t.inventory
            .iter()
            .any(|&i| r.items.get(i).is_some_and(test))
    };
    let soldier = |t: &&crate::warband::Troop| {
        t.flags & 0x30 == 0 && t.level > 0 && has(t, &|i| i.slot == "body")
    };
    let complete = |t: &&crate::warband::Troop| {
        has(t, &|i| i.slot == "head") && has(t, &|i| matches!(i.slot, "melee" | "ranged"))
    };
    let mut soldiers = r.troops.iter().filter(soldier);
    let first = soldiers.clone().next();
    soldiers.find(complete).or(first).map(|t| t.index)
}
