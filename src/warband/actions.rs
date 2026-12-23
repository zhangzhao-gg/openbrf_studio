/*
 * [INPUT]: actions.txt 中的动作段和 BRF 动画索引
 * [OUTPUT]: Action 对应的时长、时间范围和可用片段
 * [POS]: 角色预览的动作解析层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::tables::read;
use crate::{Animation, Entry};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use std::{collections::HashMap, path::Path};

#[derive(Serialize, Debug)]
pub struct Action {
    pub name: String,
    pub variants: Vec<Sequence>,
}
#[derive(Serialize, Debug)]
pub struct Sequence {
    pub animation: String,
    pub clip: Option<usize>,
    pub start: i32,
    pub end: i32,
    pub seconds: f32,
}

fn parse(text: &str, lookup: &HashMap<String, usize>) -> Result<Vec<Action>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let total: usize = lines.next().context("缺少动作总数")?.parse()?;
    let mut result = vec![];
    for _ in 0..total {
        let mut head = lines.next().context("缺少动作头")?.split_whitespace();
        let name = head.next().context("缺少动作名")?.into();
        let count = head.nth(2).context("缺少动作变体数")?.parse::<usize>()?;
        let mut variants = vec![];
        for _ in 0..count {
            let mut row = lines.next().context("缺少动作变体")?.split_whitespace();
            let seconds: f32 = row.next().context("缺少时长")?.parse()?;
            ensure!(seconds.is_finite(), "时长无效");
            let animation = row.next().context("缺少动画名")?.to_owned();
            let start = row.next().context("缺少起始帧")?.parse()?;
            let end = row.next().context("缺少结束帧")?.parse()?;
            let clip = lookup.get(&animation.to_ascii_lowercase()).copied();
            variants.push(Sequence {
                animation,
                clip,
                start,
                end,
                seconds,
            });
        }
        result.push(Action { name, variants });
    }
    Ok(result)
}
pub(super) fn load(root: &Path, animations: &[Entry<Animation>]) -> Result<Vec<Action>> {
    let path = root.join("actions.txt");
    if !path.is_file() {
        return Ok(vec![]);
    }
    let lookup = animations
        .iter()
        .enumerate()
        .map(|(i, a)| (a.record.name.to_ascii_lowercase(), i))
        .collect();
    parse(&read(&path)?, &lookup)
}
#[test]
fn respects_reversed_ranges_and_missing_animation() {
    let actions = parse("1\n draw 0 0 1\n 1.5 clip 50 12 0", &HashMap::new()).unwrap();
    let v = &actions[0].variants[0];
    assert_eq!((v.start, v.end, v.clip), (50, 12, None));
}
