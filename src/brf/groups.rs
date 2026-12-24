/*
 * [INPUT]: BRF 来源编号和原始网格名
 * [OUTPUT]: 同源模型的精度层级、数字分件与原始网格编号
 * [POS]: 资源列表、装备匹配与命令行合看共用的命名规则
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::Catalog;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Serialize)]
pub struct MeshFamily {
    pub name: String,
    pub levels: Vec<MeshLevel>,
}

#[derive(Debug, Serialize)]
pub struct MeshLevel {
    pub lod: Option<u32>,
    // 无后缀的主体和编号为 0 的分件均可独立存在。
    pub parts: Vec<(Option<u32>, usize)>,
}

fn number(s: &str) -> Option<u32> {
    if !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn split_part(name: &str) -> (&str, Option<u32>) {
    if let Some((base, suffix)) = name.rsplit_once('.')
        && !base.is_empty()
        && let Some(piece) = number(suffix)
    {
        return (base, Some(piece));
    }
    (name, None)
}

pub(crate) fn group_key(name: &str) -> &str {
    split_part(name).0
}

// 编号只在末尾解释。既有 armor.lod2.1，也有 armor.1.lod2。
pub(crate) fn parse(name: &str) -> (&str, Option<u32>, Option<u32>) {
    let (stem, piece) = split_part(name);
    if let Some((base, suffix)) = stem.rsplit_once('.')
        && !base.is_empty()
        && suffix
            .get(..3)
            .is_some_and(|s| s.eq_ignore_ascii_case("lod"))
        && let Some(lod) = number(&suffix[3..])
    {
        if piece.is_some() {
            return (base, Some(lod), piece);
        }
        let (name, part) = split_part(base);
        return (name, Some(lod), part);
    }
    (stem, None, piece)
}

type Levels = BTreeMap<Option<u32>, Vec<(Option<u32>, usize)>>;

fn collect<'a>(entries: impl Iterator<Item = (usize, &'a str)>) -> Vec<MeshFamily> {
    let mut groups: HashMap<(usize, String), (&str, Levels)> = HashMap::new();
    for (id, (source, name)) in entries.enumerate() {
        let (root, lod, piece) = parse(name);
        let group = groups
            .entry((source, root.to_ascii_lowercase()))
            .or_insert_with(|| (root, Levels::new()));
        group.1.entry(lod).or_default().push((piece, id));
    }
    let mut families = vec![];
    for (name, levels) in groups.into_values() {
        let levels: Vec<_> = levels
            .into_iter()
            .filter_map(|(lod, mut parts)| {
                parts.sort_unstable();
                // 同包出现重复编号时无法判断哪份有效，仍允许在列表手选。
                if parts.windows(2).any(|p| p[0].0 == p[1].0) {
                    return None;
                }
                Some(MeshLevel { lod, parts })
            })
            .collect();
        if levels.len() > 1 || levels.first().is_some_and(|s| s.parts.len() > 1) {
            families.push(MeshFamily {
                name: name.to_owned(),
                levels,
            });
        }
    }
    families.sort_unstable_by_key(|f| f.levels[0].parts[0].1);
    families
}

impl Catalog {
    pub fn mesh_families(&self) -> Vec<MeshFamily> {
        collect(
            self.meshes
                .iter()
                .map(|m| (m.source, m.record.name.as_str())),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups_within_a_single_archive_and_level() {
        let groups = collect(
            [
                (3, "coat.2"),
                (3, "coat.lod1.1"),
                (4, "coat.3"),
                (3, "Coat"),
                (3, "coat.1"),
                (3, "coat.2.LOD1"),
                (3, "coat.lod1"),
                (3, "coat.trim"),
                (4, "coat"),
                (3, "coat_extra"),
            ]
            .into_iter(),
        );
        assert_eq!(groups.len(), 2);
        let levels = &groups[0].levels;
        assert_eq!(levels[0].parts, [(None, 3), (Some(1), 4), (Some(2), 0)]);
        assert_eq!(levels[1].lod, Some(1));
        assert_eq!(levels[1].parts, [(None, 6), (Some(1), 1), (Some(2), 5)]);
        assert_eq!(groups[1].levels[0].parts, [(None, 8), (Some(3), 2)]);
    }

    #[test]
    fn respects_gaps_dots_and_duplicate_names() {
        assert_eq!(parse("door.north.12"), ("door.north", None, Some(12)));
        assert_eq!(parse("door.lodge"), ("door.lodge", None, None));
        assert_eq!(parse("door.lod0"), ("door", Some(0), None));
        assert_eq!(parse("楼.檐.0"), ("楼.檐", None, Some(0)));
        let groups = collect([(1, "a.11"), (1, "a.3"), (1, "b"), (1, "b"), (1, "b.2")].into_iter());
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].levels[0].parts, [(Some(3), 1), (Some(11), 0)]);
    }
}
