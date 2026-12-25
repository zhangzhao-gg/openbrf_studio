/*
 * [INPUT]: 编译后的物品、兵种、阵营、皮肤表与 BRF 网格列表
 * [OUTPUT]: Roster、同包多部件网格与桌面精度索引
 * [POS]: Catalog 的战团领域索引
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod actions;
mod face;
pub use actions::{Action, Sequence};
pub use face::Shape;
mod outfit;
pub use outfit::{Outfit, Part, Selection};
mod skins;
mod tables;
use crate::{Entry, Mesh, brf::group_key};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
pub use skins::{Face, Skin};
use std::{collections::HashMap, path::Path};
pub use tables::{Faction, Item, Model, Troop};

#[derive(Default, Debug, Serialize)]
pub struct Roster {
    pub items: Vec<Item>,
    pub troops: Vec<Troop>,
    pub factions: Vec<Faction>,
    pub skins: Vec<Skin>,
    pub actions: Vec<Action>,
    pub warnings: Vec<String>,
    #[serde(skip)]
    index: HashMap<String, Vec<usize>>,
}

fn optional<T>(
    root: &Path,
    file: &str,
    load: fn(&Path) -> Result<Vec<T>>,
) -> (Vec<T>, Option<String>) {
    if !root.join(file).is_file() {
        return (vec![], None);
    }
    match load(root) {
        Ok(rows) => (rows, None),
        Err(e) => (vec![], Some(format!("{file}  {e:#}"))),
    }
}

// 只把同一个 BRF 的同级部件放在一起，排除其他包的同名备选与 LOD。
fn group_meshes(meshes: &[Entry<Mesh>]) -> HashMap<String, Vec<usize>> {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, m) in meshes.iter().enumerate() {
        let lower = m.record.name.to_ascii_lowercase();
        let key = group_key(&lower);
        if key != lower {
            groups.entry(lower.clone()).or_insert_with(|| vec![i]);
        }
        let group = groups.entry(key.to_owned()).or_default();
        if group
            .first()
            .is_some_and(|&first| meshes[first].source != m.source)
        {
            continue;
        }
        if !group
            .iter()
            .any(|&id| meshes[id].record.name.eq_ignore_ascii_case(&lower))
        {
            group.push(i);
        }
    }
    groups
}

pub fn resolve<'a>(
    arg: &str,
    names: impl Iterator<Item = (&'a str, &'a str)>,
    kind: &str,
) -> Result<usize> {
    let mut matches = names.enumerate().filter_map(|(i, (id, label))| {
        (arg.parse::<usize>().ok() == Some(i)
            || id.eq_ignore_ascii_case(arg)
            || label.eq_ignore_ascii_case(arg))
        .then_some(i)
    });
    let i = matches
        .next()
        .with_context(|| format!("找不到{kind} {arg}"))?;
    ensure!(
        matches.next().is_none(),
        "{kind} {arg} 存在重名，请按编号指定"
    );
    Ok(i)
}

/// 不依赖资源包的文本表，可与 BRF 解析同时读取。
pub(crate) struct Tables {
    items: Vec<Item>,
    troops: Vec<Troop>,
    factions: Vec<Faction>,
    skins: Vec<Skin>,
    warnings: Vec<String>,
}

impl Tables {
    pub fn read(root: &Path) -> Self {
        std::thread::scope(|scope| {
            let items = scope.spawn(|| optional(root, "item_kinds1.txt", tables::items));
            let troops = scope.spawn(|| optional(root, "troops.txt", tables::troops));
            let (factions, no_factions) = optional(root, "factions.txt", tables::factions);
            let (skins, no_skins) = optional(root, "skins.txt", skins::load);
            let (items, no_items) = items.join().expect("读取物品表");
            let (troops, no_troops) = troops.join().expect("读取兵种表");
            Self {
                items,
                troops,
                factions,
                skins,
                warnings: [no_items, no_troops, no_factions, no_skins]
                    .into_iter()
                    .flatten()
                    .collect(),
            }
        })
    }
}

impl Roster {
    pub(crate) fn new(
        root: &Path,
        tables: Tables,
        meshes: &[Entry<Mesh>],
        animations: &[Entry<crate::Animation>],
    ) -> Self {
        let Tables {
            mut items,
            troops,
            factions,
            skins,
            mut warnings,
        } = tables;
        let actions = actions::load(root, animations).unwrap_or_else(|e| {
            warnings.push(format!("actions.txt  {e:#}"));
            vec![]
        });
        let index = group_meshes(meshes);
        for model in items.iter_mut().flat_map(|i| &mut i.models) {
            model.parts = index
                .get(&model.name.to_ascii_lowercase())
                .cloned()
                .unwrap_or_default();
        }
        Self {
            items,
            troops,
            factions,
            skins,
            actions,
            warnings,
            index,
        }
    }
    pub fn mesh_parts(&self, name: &str) -> &[usize] {
        self.index
            .get(&name.to_ascii_lowercase())
            .map_or(&[], Vec::as_slice)
    }
    pub fn troop_id(&self, arg: &str) -> Result<usize> {
        resolve(
            arg,
            self.troops.iter().map(|t| (t.id.as_str(), t.name.as_str())),
            "兵种",
        )
    }
    pub fn item_id(&self, arg: &str) -> Result<usize> {
        resolve(
            arg,
            self.items.iter().map(|t| (t.id.as_str(), t.name.as_str())),
            "物品",
        )
    }
    pub fn wearers(&self, item: usize) -> Vec<usize> {
        self.troops
            .iter()
            .filter(|t| t.inventory.contains(&item))
            .map(|t| t.index)
            .collect()
    }
    pub fn users(&self, mesh: usize) -> Vec<usize> {
        self.items
            .iter()
            .filter(|it| it.models.iter().any(|m| m.parts.contains(&mesh)))
            .map(|it| it.index)
            .collect()
    }
}

#[test]
fn respects_numeric_piece_and_lod_boundaries() {
    assert_eq!(group_key("item.lod1.3"), "item.lod1");
    assert_eq!(group_key("item.3"), "item");
    assert_eq!(group_key("item.lod2"), "item.lod2");
    assert_eq!(group_key("item.trail"), "item.trail");
}

impl crate::Catalog {
    pub fn library(&self) -> serde_json::Value {
        use serde_json::json;
        // 初始化仅发送列表字段，避免将所有几何体和完整包围盒塞入 WebView。
        let meshes = self
            .meshes
            .iter()
            .map(|m| json!({"name":m.record.name,"source":m.source,"material":m.record.material}))
            .collect::<Vec<_>>();
        json!({"summary":self.summary,"meshes":meshes,"mesh_families":self.mesh_families(),"roster":self.roster,"skeletons":self.skeletons,"animations":self.animations})
    }
    pub fn preview(&self, selection: &Selection) -> Result<serde_json::Value> {
        use serde_json::json;
        let outfit = self.outfit(selection)?;
        let mut materials = vec![];
        let mut references = vec![];
        for part in &outfit.parts {
            let m = &self.meshes[part.mesh];
            let name = part.material.as_deref().unwrap_or(&m.record.material);
            let mat = self.candidates(m.source, name).into_iter().next();
            references.push(json!({"name":m.record.name,"source":self.summary.archives[m.source].file,"material":name}));
            materials.push(mat);
        }
        let wears = outfit
            .worn
            .iter()
            .map(|(&k, &i)| (k, &self.roster.items[i]))
            .collect::<std::collections::BTreeMap<_, _>>();
        let troop = selection.troop.and_then(|i| self.roster.troops.get(i));
        Ok(
            json!({"selection":selection,"outfit":outfit,"references":references,"materials":materials,"equipment":wears,"troop":troop}),
        )
    }
}
