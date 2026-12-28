/*
 * [INPUT]: 动作表和正在播放的动作
 * [OUTPUT]: 用户选定的动作，连同动画复制到剪贴板
 * [POS]: 动作迁移的选择清单
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    action_title,
    dialogs::Dialog,
    model::Model,
    widgets::{action, entry, muted, primary, rule},
    words::tr,
};
use crate::transfer::{Op, Pick};
use nsh_base::theme;
use nsh_core::prelude::*;
use std::{collections::BTreeSet, sync::Arc};

struct Row {
    id: usize,
    name: String,
    title: String,
    animations: String,
}

pub fn open(model: Model) {
    model.dialog.set(Some(Dialog::Motions));
}

pub fn view(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let Some(c) = model.current() else {
        return row();
    };
    let playing = untracked(|| model.playback.with(|p| p.action.clone()));
    let mut rows: Vec<Row> = c
        .roster
        .actions
        .iter()
        .enumerate()
        .filter(|(_, a)| !a.variants.is_empty())
        .map(|(id, a)| {
            let mut names: Vec<_> = a.variants.iter().map(|v| v.animation.as_str()).collect();
            names.dedup();
            Row {
                id,
                title: action_title(&a.name),
                name: a.name.clone(),
                animations: names.join(" · "),
            }
        })
        .collect();
    // 正在播放的动作排在最前。不预先勾选，否则搜索后看不到它却会一起复制
    rows.sort_by_key(|r| r.name != playing);
    let rows = stored(Arc::new(rows));
    let chosen = signal(BTreeSet::<usize>::new());
    let query = signal(String::new());
    let shown = computed(move || {
        let query = query.with(|q| q.trim().to_lowercase());
        rows.with(|rows| {
            let hits = |r: &Row| {
                [&r.name, &r.title, &r.animations]
                    .iter()
                    .any(|t| t.to_lowercase().contains(&query))
            };
            let hits = (0..rows.len()).filter(|&i| hits(&rows[i]));
            hits.collect::<Vec<_>>()
        })
    });
    let line = move |at: usize| {
        let index = move || shown.with(|s| s.get(at).copied());
        let read = move |look: fn(&Row) -> String| {
            index()
                .and_then(|i| rows.with(|r| r.get(i).map(look)))
                .unwrap_or_default()
        };
        let id = move || index().and_then(|i| rows.with(|r| r.get(i).map(|r| r.id)));
        let on = move || id().is_some_and(|id| chosen.with(|c| c.contains(&id)));
        row()
            .h(px(44.))
            .flex_row()
            .items_center()
            .gap(px(12.))
            .px(px(18.))
            .role(AccessibilityRole::Checkbox)
            .accessibility_state(move || AccessibilityState {
                selected: on(),
                ..Default::default()
            })
            .hover(|s| s.bg(move || theme().secondary))
            .on_press(move || {
                if let Some(id) = untracked(id) {
                    chosen.update(|c| {
                        if !c.remove(&id) {
                            c.insert(id);
                        }
                    });
                }
            })
            .child(muted(move || if on() { "✓" } else { "＋" }.to_owned()).w(px(14.)))
            .child(
                row()
                    .flex_1()
                    .child(
                        text(move || read(|r| r.title.clone()))
                            .text_sm()
                            .number_of_lines(1),
                    )
                    .child(muted(move || read(|r| r.animations.clone())).number_of_lines(1)),
            )
    };
    row()
        .flex_shrink(1.)
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .px(px(18.))
                .py(px(10.))
                .child(row().flex_1().child(entry(
                    tr().motions.search,
                    query,
                    tr().motions.search_hint,
                )))
                .child(action(
                    tr().motions.choose_all.to_owned(),
                    || false,
                    move || {
                        let ids = untracked(|| shown.get());
                        let ids = rows.with(|r| ids.iter().map(|&i| r[i].id).collect::<Vec<_>>());
                        chosen.update(|c| c.extend(ids));
                    },
                ))
                .child(action(
                    tr().common.clear.to_owned(),
                    || false,
                    move || {
                        chosen.set(BTreeSet::new());
                    },
                )),
        )
        .child(rule())
        .child(
            list(move || shown.with(Vec::len), move |at| line(at.index()))
                .estimated_item_size(px(44.))
                .label(tr().motions.list)
                .h(px(400.)),
        )
        .child(rule())
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(14.))
                .px(px(18.))
                .py(px(12.))
                .child(muted(tr().motions.hint.to_owned()).flex_1())
                .child(primary(
                    move || (tr().motions.copy)(chosen.with(BTreeSet::len)),
                    move || chosen.with(|c| !c.is_empty()),
                    move || {
                        let pick = Pick {
                            actions: untracked(|| chosen.get()).into_iter().collect(),
                            ..Pick::default()
                        };
                        model.dialog.set(None);
                        model.copy(Op::Action, Some(pick));
                    },
                )),
        )
}
