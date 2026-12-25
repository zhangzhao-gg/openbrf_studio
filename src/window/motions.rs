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
    let rows: Vec<Row> = c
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
    let current = rows.iter().find(|r| r.name == playing).map(|r| r.id);
    let rows = stored(Arc::new(rows));
    let chosen = signal(current.into_iter().collect::<BTreeSet<_>>());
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
                .child(
                    row()
                        .flex_1()
                        .child(entry("搜索动作", query, "搜索动作名或动画名")),
                )
                .child(action(
                    "选中列出的全部".to_owned(),
                    || false,
                    move || {
                        let ids = untracked(|| shown.get());
                        let ids = rows.with(|r| ids.iter().map(|&i| r[i].id).collect::<Vec<_>>());
                        chosen.update(|c| c.extend(ids));
                    },
                ))
                .child(action(
                    "清空".to_owned(),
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
                .label("动作列表")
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
                .child(
                    muted(
                        "带上动作引用的动画。目标的同名动作会被替换，其余动作的顺序号不变。"
                            .to_owned(),
                    )
                    .flex_1(),
                )
                .child(primary(
                    move || format!("复制 {} 个动作", chosen.with(BTreeSet::len)),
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
