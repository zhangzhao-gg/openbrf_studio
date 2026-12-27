/*
 * [INPUT]: 各编译表的原文，或内容包自带的 ids.json
 * [OUTPUT]: 编号与名称的对应，以及换到另一个模组的编号
 * [POS]: 编译后的脚本用带类型的数字引用资源，合并时按名称换算
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
};

/// 引用的高 8 位是类型，其余是编号。
const SHIFT: u32 = 56;
/// 内容包只带用得到的名称，编号按这份文件的顺序。
pub(crate) const FILE: &str = "ids.json";

/// 类型编号、所在文件和名称前缀。
const KINDS: [(u8, &str, &str); 17] = [
    (3, "strings.txt", "str_"),
    (4, "item_kinds1.txt", "itm_"),
    (5, "troops.txt", "trp_"),
    (6, "factions.txt", "fac_"),
    (7, "quests.txt", "qst_"),
    (8, "party_templates.txt", "pt_"),
    (10, "scenes.txt", "scn_"),
    (11, "mission_templates.txt", "mst_"),
    (12, "menus.txt", "menu_"),
    (13, "scripts.txt", ""),
    (14, "particle_systems.txt", "psys_"),
    (15, "scene_props.txt", "spr_"),
    (16, "sounds.txt", "snd_"),
    (19, "skills.txt", "skl_"),
    (20, "meshes.txt", "mesh_"),
    (22, "quick_strings.txt", "qstr_"),
    (24, "tableau_materials.txt", "tab_"),
];

/// 一个模组的名称表，用到哪种才读哪种。
pub(crate) struct Ids {
    root: PathBuf,
    /// 内容包自带的名称，可以继续添加。
    pack: Option<BTreeMap<u8, Vec<String>>>,
    loaded: HashMap<u8, Vec<String>>,
}

impl Ids {
    pub fn open(root: &Path) -> Result<Self> {
        let file = root.join(FILE);
        let pack = if file.is_file() {
            let bytes = std::fs::read(&file)?;
            Some(serde_json::from_slice(&bytes).context("ids.json 格式不对")?)
        } else {
            None
        };
        Ok(Self {
            root: root.to_owned(),
            pack,
            loaded: HashMap::new(),
        })
    }

    fn names(&mut self, kind: u8) -> &[String] {
        if let Some(names) = self.pack.as_ref().and_then(|p| p.get(&kind)) {
            return names;
        }
        let root = &self.root;
        self.loaded.entry(kind).or_insert_with(|| {
            let Some((_, file, prefix)) = KINDS.iter().find(|k| k.0 == kind) else {
                return vec![];
            };
            let text = super::tables::read(&root.join(file)).unwrap_or_default();
            text.lines().filter_map(|line| name(line, prefix)).collect()
        })
    }

    fn name(&mut self, kind: u8, id: usize) -> Option<String> {
        self.names(kind).get(id).cloned()
    }

    pub fn find(&mut self, kind: u8, name: &str) -> Option<usize> {
        self.names(kind).iter().position(|n| n == name)
    }

    /// 内容包里没有的名称加在末尾。普通模组返回 None。
    fn add(&mut self, kind: u8, name: &str) -> Option<usize> {
        let list = self.pack.as_mut()?.entry(kind).or_default();
        list.push(name.to_owned());
        Some(list.len() - 1)
    }

    pub fn pack(&self) -> Option<&BTreeMap<u8, Vec<String>>> {
        self.pack.as_ref()
    }
}

fn name(line: &str, prefix: &str) -> Option<String> {
    let mut words = line.split_whitespace();
    let first = words.next()?;
    let second = words.next();
    if prefix.is_empty() {
        // 脚本表里名称后面跟着 -1，其余是代码
        let named = first.starts_with(|c: char| c.is_ascii_alphabetic());
        return (named && second == Some("-1")).then(|| first.to_owned());
    }
    // 阵营的名称前面有上一条的关系数
    let mut words = [Some(first), second].into_iter().flatten();
    words.find(|w| w.starts_with(prefix)).map(str::to_owned)
}

/// 把一段编译后的代码里的引用换到目标模组。`renamed` 是合并时改了名的资源。
/// 返回新代码，目标没有的名称放进 `missing`。
pub(crate) fn translate(
    code: &str,
    from: &mut Ids,
    to: &mut Ids,
    renamed: &HashMap<String, usize>,
    missing: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(code.len());
    let mut rest = code;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        if digits == 0 {
            let next = rest
                .find(|c: char| c.is_ascii_digit())
                .unwrap_or(rest.len());
            out.push_str(&rest[..next]);
            rest = &rest[next..];
            continue;
        }
        let (word, tail) = rest.split_at(digits);
        rest = tail;
        let value: Option<u64> = word.parse().ok();
        let kind = value.map_or(0, |v| (v >> SHIFT) as u8);
        // 寄存器、局部变量和普通数字不用换
        let Some((_, file, _)) = KINDS.iter().find(|k| k.0 == kind) else {
            out.push_str(word);
            continue;
        };
        let id = value.unwrap_or(0) & ((1 << SHIFT) - 1);
        let Some(name) = from.name(kind, id as usize) else {
            missing.push(format!("{file} 第 {id} 项"));
            out.push_str(word);
            continue;
        };
        let new = renamed.get(&name).copied();
        let new = new.or_else(|| to.find(kind, &name));
        match new.or_else(|| to.add(kind, &name)) {
            Some(new) => out.push_str(&(u64::from(kind) << SHIFT | new as u64).to_string()),
            None => {
                missing.push(name);
                out.push_str(word);
            }
        }
    }
    out
}
