/*
 * [INPUT]: Model 的页面、筛选条件、当前选择与资源索引
 * [OUTPUT]: 浏览历史、筛选、键盘导航、分件选择和 LOD 切换
 * [POS]: 窗口状态的浏览操作，选择变更由父模块装配到舞台
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Filter, Memory, Model, Page, Scope, Selection, filter};
use nsh_core::prelude::*;

impl Model {
    /// 记住当前页的筛选和选择。
    pub(super) fn leave(self) {
        let (page, memory) = untracked(|| {
            let memory = Memory {
                filter: self.filter.get(),
                selection: self.selection.get(),
            };
            (self.page.get(), memory)
        });
        if memory.selection.current.is_some() {
            self.memory.update(|m| drop(m.insert(page, memory)));
        }
    }

    /// 切换页面。给出编号时定位到该记录，否则回到这一页上次的位置。
    pub fn go(self, page: Page, id: Option<usize>) {
        let Some(c) = self.current() else { return };
        let id = id.filter(|&id| filter::exists(&c, page, id));
        batch(|| {
            self.leave();
            self.editing.set(false);
            self.page.set(page);
            if page.is_asset() {
                self.asset.set(page);
            }
            let prior = untracked(|| self.memory.with(|m| m.get(&page).cloned()));
            let filter = match id {
                Some(id) => Filter::showing(&c, page, id),
                None => prior
                    .as_ref()
                    .map_or_else(|| Filter::starting(&c, page), |m| m.filter.clone()),
            };
            self.filter.set(filter);
            self.refresh();
            let rows = untracked(|| self.rows.get());
            let back = prior.map(|m| m.selection).filter(|s| {
                id.is_none() && (s.explicit || s.current.is_some_and(|c| rows.contains(&c)))
            });
            match (id, back) {
                (Some(id), _) => self.choose(Selection::preview(id), false),
                (None, Some(chosen)) => self.choose(chosen, false),
                (None, None) => self.first(),
            }
            self.reveal_current();
        });
    }

    /// 修改筛选条件。手动选中的网格保留，其余跟随首条结果。
    pub fn narrow(self, change: impl FnOnce(&mut Filter)) {
        batch(|| {
            self.filter.update(change);
            self.refresh();
            let page = untracked(|| self.page.get());
            if page != Page::Mesh || !untracked(|| self.selection.with(|s| s.explicit)) {
                self.first();
                self.reveal.set(Some(0));
            }
        });
    }

    pub(super) fn refresh(self) {
        let rows = untracked(|| {
            self.library.with(|l| {
                l.as_ref()
                    .map_or(vec![], |c| self.filter.with(|f| f.rows(c, self.page.get())))
            })
        });
        self.rows.set(rows);
    }

    fn first(self) {
        match untracked(|| self.rows.with(|r| r.first().copied())) {
            Some(id) => self.choose(Selection::preview(id), false),
            None => self.choose(Selection::default(), false),
        }
    }

    pub(super) fn reveal_current(self) {
        let at = untracked(|| {
            let id = self.selection.with(|s| s.current)?;
            self.rows.with(|r| r.iter().position(|&i| i == id))
        });
        if at.is_some() {
            self.reveal.set(at);
        }
    }

    /// 点击列表中的一行。
    pub fn click(self, id: usize, shift: bool, add: bool) {
        let mesh = untracked(|| self.page.get()) == Page::Mesh;
        let (before, rows) = untracked(|| (self.selection.get(), self.rows.get()));
        let next = if mesh {
            before.clicked(id, &rows, shift, add)
        } else {
            Selection::single(id)
        };
        if next.ids == before.ids && next.current == before.current {
            return self.selection.set(next);
        }
        self.choose(next, false);
    }

    /// 上下移动当前行。
    pub fn step(self, by: isize, extend: bool) {
        let next = untracked(|| {
            let current = self.selection.with(|s| s.current)?;
            self.rows.with(|rows| {
                let at = rows.iter().position(|&i| i == current)?;
                rows.get(at.checked_add_signed(by)?).copied()
            })
        });
        let Some(id) = next else { return };
        if extend {
            self.click(id, true, false);
        } else {
            self.choose(Selection::preview(id), false);
        }
        self.reveal_current();
    }

    /// 选中同包同精度的全部分件。
    pub fn group(self) {
        let ids = self.current().and_then(|c| {
            let chosen = untracked(|| self.selection.get());
            let place = c.families().place(&chosen)?;
            let ids = place.level.parts.iter().map(|p| p.1).collect::<Vec<_>>();
            (ids.len() > 1 && !place.whole).then_some((ids, chosen.current?))
        });
        if let Some((ids, current)) = ids {
            self.choose(Selection::of(ids, current), false);
            self.uncover();
        }
    }

    /// 只保留属性栏正在显示的一件。
    pub fn isolate(self) {
        if let Some(id) = untracked(|| self.selection.with(|s| s.current)) {
            self.choose(Selection::single(id), false);
        }
    }

    /// 清空手动选择。
    pub fn clear(self) {
        self.choose(Selection::default(), false);
    }

    /// 换看同一模型的另一精度，镜头不变。
    pub fn level(self, index: usize) {
        let next = self.current().and_then(|c| {
            let chosen = untracked(|| self.selection.get());
            let place = c.families().place(&chosen)?;
            c.families()
                .at_level(&chosen, place.family.levels.get(index)?)
        });
        if let Some(next) = next {
            self.choose(next, true);
            self.uncover();
        }
    }

    /// 选中的网格被筛掉时放宽筛选条件。
    fn uncover(self) {
        let Some(c) = self.current() else { return };
        let (chosen, rows) = untracked(|| (self.selection.get(), self.rows.get()));
        let Some(current) = chosen.current else {
            return;
        };
        if chosen.ids.iter().any(|id| !rows.contains(id)) {
            let entry = &c.meshes[current];
            let family = c.families().place(&chosen);
            self.filter.update(|f| {
                f.lod |= chosen
                    .ids
                    .iter()
                    .any(|&i| filter::is_lod(&c.meshes[i].record.name));
                if !f.query.is_empty() {
                    f.query = family.map_or(entry.record.name.clone(), |p| p.family.name.clone());
                }
                if !f.keeps_source(&c, entry.source) {
                    (f.scope, f.group) = (Scope::All, None);
                }
            });
            self.refresh();
        }
        self.reveal_current();
    }

    /// 切换属性栏显示的分件。
    pub fn focus(self, id: usize) {
        if untracked(|| self.selection.with(|s| s.ids.contains(&id))) {
            self.selection.update(|s| s.focus(id));
            self.reveal_current();
        }
    }
}
