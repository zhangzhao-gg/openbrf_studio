/*
 * [INPUT]: 同源分件、精度层级、列表的可见顺序和点击时的修饰键
 * [OUTPUT]: 单选、连选、整组和同级切换后的选集
 * [POS]: 列表、属性栏与视口共用的选择规则
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{MeshFamily, MeshLevel};
use std::collections::{BTreeSet, HashMap};

type Piece = Option<u32>;

/// 按网格编号查找它所属的模型、精度和分件编号。
pub struct Families {
    list: Vec<MeshFamily>,
    index: HashMap<usize, (usize, usize, Piece)>,
}

/// 当前分件在模型里的位置。
pub struct Place<'a> {
    pub family: &'a MeshFamily,
    pub level: &'a MeshLevel,
    piece: Piece,
    /// 选中的分件都属于同一模型的同一精度。
    pub same_level: bool,
    /// 已选中这一精度的全部分件。
    pub whole: bool,
}

impl Families {
    pub fn new(list: Vec<MeshFamily>) -> Self {
        let mut index = HashMap::new();
        for (f, family) in list.iter().enumerate() {
            for (l, level) in family.levels.iter().enumerate() {
                for &(piece, id) in &level.parts {
                    index.insert(id, (f, l, piece));
                }
            }
        }
        Self { list, index }
    }

    pub fn place(&self, chosen: &Selection) -> Option<Place<'_>> {
        let at = |id| self.index.get(&id).map(|&(f, l, _)| (f, l));
        let &(f, l, piece) = self.index.get(&chosen.current?)?;
        let (family, level) = (&self.list[f], &self.list[f].levels[l]);
        let same_level = chosen.ids.iter().all(|&id| at(id) == Some((f, l)));
        Some(Place {
            family,
            level,
            piece,
            same_level,
            whole: same_level && chosen.ids.len() == level.parts.len(),
        })
    }

    /// 切换到同一模型的另一精度。缺少对应分件时返回空值。
    pub fn at_level(&self, chosen: &Selection, target: &MeshLevel) -> Option<Selection> {
        let place = self.place(chosen).filter(|p| p.same_level)?;
        let mut parts = target.parts.clone();
        if !place.whole {
            // 部分选择只允许两边都能唯一对应的分件
            let wanted: BTreeSet<Piece> = chosen.ids.iter().map(|id| self.index[id].2).collect();
            let count = chosen.ids.len();
            let matched = place.level.parts.iter().filter(|p| wanted.contains(&p.0));
            parts.retain(|p| wanted.contains(&p.0));
            let found: BTreeSet<Piece> = parts.iter().map(|p| p.0).collect();
            if matched.count() != count
                || parts.len() != count
                || wanted.len() != count
                || found.len() != count
            {
                return None;
            }
        }
        let current = parts
            .iter()
            .find(|p| p.0 == place.piece)
            .or(parts.first())?
            .1;
        Some(Selection::of(
            parts.into_iter().map(|p| p.1).collect(),
            current,
        ))
    }
}

/// 选中的编号。除网格外最多一个。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Selection {
    pub ids: Vec<usize>,
    /// 属性栏显示的一件。
    pub current: Option<usize>,
    anchor: Option<usize>,
    /// 用户点选的，换筛选条件时保留。搜索自动选中的首行不算。
    pub explicit: bool,
}

impl Selection {
    pub fn of(ids: Vec<usize>, current: usize) -> Self {
        Self {
            ids,
            current: Some(current),
            anchor: Some(current),
            explicit: true,
        }
    }

    pub fn single(id: usize) -> Self {
        Self::of(vec![id], id)
    }

    /// 搜索时首行随结果更新。
    pub fn preview(id: usize) -> Self {
        Self {
            explicit: false,
            ..Self::single(id)
        }
    }

    pub fn focus(&mut self, id: usize) {
        if self.ids.contains(&id) {
            (self.current, self.anchor) = (Some(id), Some(id));
        }
    }

    pub fn clicked(&self, id: usize, visible: &[usize], shift: bool, add: bool) -> Self {
        let at = |id| visible.iter().position(|&v| v == id);
        let range = shift.then(|| Some((at(self.anchor?)?, at(id)?))).flatten();
        if let Some((from, to)) = range {
            // 始终以首次点选的行为起点，反向缩短范围时也不移动它
            let mut ids = if add { self.ids.clone() } else { vec![] };
            for &id in &visible[from.min(to)..=from.max(to)] {
                if !ids.contains(&id) {
                    ids.push(id);
                }
            }
            return Self {
                ids,
                current: Some(id),
                ..self.clone()
            }
            .picked();
        }
        if !add {
            return Self::single(id);
        }
        let mut ids = self.ids.clone();
        match ids.iter().position(|&i| i == id) {
            Some(i) => drop(ids.remove(i)),
            None => ids.push(id),
        }
        let current = [Some(id), self.current]
            .into_iter()
            .flatten()
            .find(|c| ids.contains(c))
            .or(ids.last().copied());
        Self {
            ids,
            current,
            anchor: current,
            explicit: true,
        }
        .picked()
    }

    fn picked(mut self) -> Self {
        self.explicit = !self.ids.is_empty();
        self
    }
}
