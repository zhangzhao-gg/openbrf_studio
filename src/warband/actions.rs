/*
 * [INPUT]: actions.txt 中的动作段和 BRF 动画索引
 * [OUTPUT]: Action 对应的时长、时间范围和可用片段，以及保留原文的动作表
 * [POS]: 角色预览的动作解析层，动作迁移也由此读写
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
    /// arf 标志，低 8 位是过渡，其余见模块系统 header_animations.py。
    pub flags: u32,
    /// 两个声音点，各占 8 位，0 表示没有。
    pub sounds: u32,
}

impl Sequence {
    pub fn cyclic(&self) -> bool {
        self.flags & 0x1000_0000 != 0
    }
    /// 从上一个动作过渡的帧数，没有指定时为空。
    pub fn blend(&self) -> Option<u8> {
        ((self.flags & 0xff) as u8).checked_sub(1)
    }
    /// 声音点在动作中的位置，0 到 1。
    pub fn sounds(&self) -> impl Iterator<Item = f64> {
        let parts = [self.sounds & 0xff, self.sounds >> 8 & 0xff];
        parts
            .into_iter()
            .filter(|&v| v > 0)
            .map(|v| f64::from(v) / 255.)
    }
}

fn parse(text: &str, lookup: &HashMap<String, usize>) -> Result<Vec<Action>> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let total: usize = lines.next().context("缺少动作总数")?.parse()?;
    let mut result = vec![];
    for _ in 0..total {
        let mut head = lines.next().context("缺少动作头")?.split_whitespace();
        let name = head.next().context("缺少动作名")?.into();
        // 骑砍 1 的动作头比战团少一列标志，变体数都在最后
        let count = head.last().context("缺少动作变体数")?.parse::<usize>()?;
        let mut variants = vec![];
        for _ in 0..count {
            let mut row = lines.next().context("缺少动作变体")?.split_whitespace();
            let seconds: f32 = row.next().context("缺少时长")?.parse()?;
            ensure!(seconds.is_finite(), "时长无效");
            let animation = row.next().context("缺少动画名")?.to_owned();
            let start = row.next().context("缺少起始帧")?.parse()?;
            let end = row.next().context("缺少结束帧")?.parse()?;
            let clip = lookup.get(&animation.to_ascii_lowercase()).copied();
            let mut number = || row.next().and_then(|v| v.parse::<i64>().ok()).unwrap_or(0) as u32;
            variants.push(Sequence {
                animation,
                clip,
                start,
                end,
                seconds,
                flags: number(),
                sounds: number(),
            });
        }
        result.push(Action { name, variants });
    }
    Ok(result)
}
/// 一个动作在表中的行。首行是动作头，其余是变体。
#[derive(Clone)]
pub(crate) struct Block {
    pub name: String,
    pub lines: Vec<String>,
}

impl Block {
    /// 每个变体引用的动画名，可以就地改写。
    pub fn rename(&mut self, new: impl Fn(&str) -> Option<String>) {
        for line in &mut self.lines[1..] {
            let mut words = line.split_whitespace();
            let (Some(seconds), Some(old)) = (words.next(), words.next()) else {
                continue;
            };
            if let Some(new) = new(old) {
                // 只换第二列，其余空白和数字保持原样
                let after = line.find(seconds).unwrap_or(0) + seconds.len();
                let start = after + line[after..].find(old).unwrap_or(0);
                let end = start + old.len();
                line.replace_range(start..end, &new);
            }
        }
    }

    /// 第一个变体引用的动画。
    pub fn clip(&self) -> &str {
        let line = self.lines.get(1).map_or("", String::as_str);
        line.split_whitespace().nth(1).unwrap_or("")
    }

    /// 每个变体的动画名和起止帧。
    pub fn spans(&self) -> Vec<(String, i32, i32)> {
        let span = |line: &String| {
            let mut words = line.split_whitespace().skip(1);
            let clip = words.next()?.to_owned();
            Some((
                clip,
                words.next()?.parse().ok()?,
                words.next()?.parse().ok()?,
            ))
        };
        self.lines[1..].iter().filter_map(span).collect()
    }

    /// 一个变体引用的动画名。
    pub fn plays(&self, variant: usize) -> Result<String> {
        let line = self.lines.get(variant + 1);
        let clip = line.and_then(|l| l.split_whitespace().nth(1));
        let missing = || format!("动作 {} 没有第 {variant} 个变体", self.name);
        clip.map(str::to_owned).with_context(missing)
    }

    /// 改写一个变体的整行。
    pub fn edit(&mut self, variant: usize, new: impl Fn(&str) -> Result<String>) -> Result<()> {
        let line = self.lines.get_mut(variant + 1);
        let line = line.with_context(|| format!("动作 {} 没有第 {variant} 个变体", self.name))?;
        *line = new(line)?;
        Ok(())
    }

    /// 改写动作头的两组标志，没有指定的保持原样。
    pub fn mark(&mut self, flags: Option<u32>, master: Option<u32>) -> Result<()> {
        let mut words: Vec<String> = self.lines[0]
            .split_whitespace()
            .map(str::to_owned)
            .collect();
        ensure!(
            words.len() == 4 || master.is_none(),
            "骑砍 1 的动作表没有 master 这一列"
        );
        for (at, value) in [(1, flags), (2, master)] {
            if let Some(value) = value {
                words[at] = value.to_string();
            }
        }
        let (head, count) = words.split_at(words.len() - 1);
        self.lines[0] = format!(" {}  {}", head.join(" "), count[0]);
        Ok(())
    }

    /// 骑砍 1 的动作头是名称、标志、变体数，战团在标志后多一列主标志。
    pub fn columns(&self) -> usize {
        self.lines[0].split_whitespace().count()
    }
}

/// 逐行保留原文的动作表。编译后的脚本按顺序号引用动作，所以同名动作在原位替换，
/// 新动作只加在末尾。
pub(crate) struct Table {
    total: String,
    pub blocks: Vec<Block>,
    tail: String,
    end: &'static str,
}

impl Table {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let text = std::str::from_utf8(bytes).context("actions.txt 含有非 UTF-8 文字")?;
        let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let mut rest = text;
        let mut line = || -> Result<String> {
            loop {
                ensure!(!rest.is_empty(), "actions.txt 不完整");
                let (head, tail) = rest.split_once('\n').unwrap_or((rest, ""));
                rest = tail;
                let head = head.strip_suffix('\r').unwrap_or(head);
                if !head.trim().is_empty() {
                    return Ok(head.to_owned());
                }
            }
        };
        let total = line()?;
        let mut blocks = vec![];
        for _ in 0..total.trim().parse::<usize>().context("动作总数无效")? {
            let head = line()?;
            let mut words = head.split_whitespace();
            let name = words.next().context("缺少动作名")?.to_owned();
            let count: usize = words.last().context("缺少动作变体数")?.parse()?;
            let mut lines = vec![head];
            for _ in 0..count {
                lines.push(line()?);
            }
            blocks.push(Block { name, lines });
        }
        Ok(Self {
            total,
            blocks,
            tail: rest.to_owned(),
            end,
        })
    }

    /// 放入一个动作，返回是否替换了同名动作。
    pub fn put(&mut self, mut block: Block) -> Result<bool> {
        if let Some(columns) = self.blocks.first().map(Block::columns) {
            let mut words: Vec<_> = block.lines[0].split_whitespace().collect();
            match (words.len(), columns) {
                (4, 3) => drop(words.remove(2)),
                (3, 4) => words.insert(2, "0"),
                (a, b) => ensure!(a == b, "动作头的列数不同，无法迁移 {}", block.name),
            }
            if block.columns() != columns {
                block.lines[0] = format!(" {}", words.join(" "));
            }
        }
        let same = |b: &&mut Block| b.name == block.name;
        if let Some(old) = self.blocks.iter_mut().find(same) {
            *old = block;
            return Ok(true);
        }
        self.blocks.push(block);
        let count = self.blocks.len().to_string();
        let old = self.total.trim().to_owned();
        self.total = self.total.replacen(&old, &count, 1);
        Ok(false)
    }

    pub fn bytes(&self) -> Vec<u8> {
        let lines = std::iter::once(&self.total).chain(self.blocks.iter().flat_map(|b| &b.lines));
        let mut out = String::new();
        for line in lines {
            out.push_str(line);
            out.push_str(self.end);
        }
        out.push_str(&self.tail);
        out.into_bytes()
    }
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

/// 数值取自战团 Native 的 actions.txt。
#[test]
fn reads_loops_blends_and_sound_points() {
    let text = "1\n walk_forward 256 17825792  1\n  1.000000 man_walk 0 32 805306628 58726 0.0 0.0 0.0  0.0";
    let actions = parse(text, &HashMap::new()).unwrap();
    let v = &actions[0].variants[0];
    assert!(v.cyclic());
    assert_eq!(v.blend(), Some(3));
    let points: Vec<_> = v.sounds().map(|p| (p * 100.).round()).collect();
    assert_eq!(points, [40., 90.]);
}
