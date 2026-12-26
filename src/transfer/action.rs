/*
 * [INPUT]: 选中的动作、来源与目标的动作表和动画记录
 * [OUTPUT]: 按需更新 actions.txt，独立补齐目标缺少的动画
 * [POS]: 动作迁移，已有动作的顺序号保持不变
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::*;
use crate::{Animation, Skeleton, warband::ActionTable};
use std::collections::btree_map::Entry;

const KIND: &str = "skeleton_anim";

fn table(c: &Catalog) -> Result<(String, ActionTable)> {
    let bytes = fs::read(c.root.join("actions.txt"))
        .with_context(|| format!("{} 没有 actions.txt", c.summary.module))?;
    Ok((digest(&bytes), ActionTable::parse(&bytes)?))
}

/// 引擎按名称取动画，同名时以最后加载的为准。
fn named<'a>(c: &'a Catalog, name: &str) -> Option<&'a crate::Entry<Animation>> {
    let mut hits = c.animations.iter().rev();
    hits.find(|a| a.record.name.eq_ignore_ascii_case(name))
}

/// 与 named 取同一条，同包重名时也以最后一条为准。
fn clip<'a>(bank: &'a Archive, name: &str) -> Result<&'a Record> {
    bank.records(KIND)
        .filter(|r| r.name.eq_ignore_ascii_case(name))
        .last()
        .with_context(|| format!("找不到动画 {name}"))
}

/// 骨骼数量相同的骨架，取骨骼名和层级用于比较。
fn rigs(c: &Catalog, bones: u32) -> impl Iterator<Item = &Skeleton> {
    let all = c.skeletons.iter().map(|s| &s.record);
    all.filter(move |s| s.bones.len() == bones as usize)
}

fn alike(a: &Skeleton, b: &Skeleton) -> bool {
    a.bones
        .iter()
        .zip(&b.bones)
        .all(|(a, b)| a.parent == b.parent && a.name.eq_ignore_ascii_case(&b.name))
}

impl Work<'_> {
    pub(super) fn actions(&mut self) -> Result<()> {
        ensure!(!self.req.pick.actions.is_empty(), "请选择动作");
        let (_, mut from) = table(self.src)?;
        let (before, mut to) = table(self.dst)?;
        let mut moved = BTreeMap::new();
        let mut banks = BTreeMap::new();
        let mut added = vec![];
        let mut table_changed = false;
        let picked: BTreeSet<_> = self.req.pick.actions.iter().copied().collect();
        for id in picked {
            let action = self.src.roster.actions.get(id).context("动作编号无效")?;
            let names: BTreeSet<_> = action
                .variants
                .iter()
                .map(|v| v.animation.clone())
                .collect();
            for name in names {
                if let Entry::Vacant(slot) = moved.entry(name.to_ascii_lowercase()) {
                    slot.insert(self.animation(&name, &mut added, &mut banks)?);
                }
            }
            let at = from.blocks.iter().position(|b| b.name == action.name);
            let mut block = from.blocks.remove(at.context("动作已改变，请重新扫描")?);
            if to
                .blocks
                .first()
                .is_some_and(|b| b.columns() != block.columns())
            {
                self.plan.warnings.insert(
                    "一边是骑砍 1 格式的动作表，另一边是战团格式。动作头已按目标的列数改写，标志含义可能不同，请进游戏核对"
                        .into(),
                );
            }
            block.rename(|old| moved.get(&old.to_ascii_lowercase()).cloned());
            let same = to
                .blocks
                .iter()
                .any(|b| b.name == block.name && b.lines == block.lines);
            if same {
                self.map("action", &action.name, &action.name, "reuse");
                continue;
            }
            let replaced = to.put(block)?;
            table_changed = true;
            let verb = if replaced { "update" } else { "insert" };
            self.map("action", &action.name, &action.name, verb);
        }
        // 动作定义可复用时，目标 BRF 仍可能缺少它引用的动画。
        if table_changed {
            self.job
                .add(false, "actions.txt".into(), Some(&before), Some(to.bytes()))?;
            self.plan.warnings.insert(
                "已有动作保留顺序号，新动作加在表尾。由模块系统编译的 MOD 请同步修改 module_animations.py，否则下次编译会覆盖"
                    .into(),
            );
        }
        if !added.is_empty() {
            self.open_output()?;
            for record in added {
                self.out.insert(KIND, record);
            }
            self.store_output()?;
        }
        Ok(())
    }

    /// 目标中与来源动画等价的名称。缺少时加入待写入的记录，同名但内容不同时改名。
    fn animation(
        &mut self,
        name: &str,
        added: &mut Vec<Record>,
        banks: &mut BTreeMap<usize, Archive>,
    ) -> Result<String> {
        let Some(entry) = named(self.src, name) else {
            ensure!(named(self.dst, name).is_some(), "找不到动画 {name}");
            self.plan
                .warnings
                .insert(format!("来源没有动画 {name}，沿用目标的同名动画"));
            self.map("animation", name, name, "reuse");
            return Ok(name.to_owned());
        };
        let bones = entry.record.bones;
        let mut theirs = rigs(self.dst, bones).peekable();
        if theirs.peek().is_none() {
            self.plan.warnings.insert(format!(
                "目标没有 {bones} 根骨骼的骨架，{name} 可能无法播放"
            ));
        } else if let Some(ours) = rigs(self.src, bones).next()
            && !theirs.any(|s| alike(ours, s))
        {
            self.plan.warnings.insert(format!(
                "两边 {bones} 根骨骼的骨架名称或层级不同，{name} 播放后姿势可能不对"
            ));
        }
        let mut record = clip(self.input(entry.source)?, name)?.clone();
        for n in 0..10000 {
            let new = match n {
                0 => record.name.clone(),
                n => format!("studio{n}_{}", record.name),
            };
            valid(&new)?;
            let taken = added.iter().any(|r| r.name.eq_ignore_ascii_case(&new));
            let old = named(self.dst, &new);
            if let Some(old) = old
                && let Entry::Vacant(slot) = banks.entry(old.source)
            {
                slot.insert(read(self.dst, old.source)?);
            }
            match old {
                None if !taken => {
                    self.map("animation", name, &new, "insert");
                    record.rename(&new);
                    added.push(record);
                    return Ok(new);
                }
                Some(old) if clip(&banks[&old.source], &new)?.data == record.data => {
                    self.map("animation", name, &new, "reuse");
                    return Ok(new);
                }
                _ => {}
            }
        }
        bail!("无法分配动画名")
    }
}
