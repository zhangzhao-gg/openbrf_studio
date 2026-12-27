/*
 * [INPUT]: 兵种当前穿戴与库存
 * [OUTPUT]: 用户逐件选定的装备，完整复制到剪贴板
 * [POS]: 兵种装备迁移的选择清单
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    dialogs::Dialog,
    filter::slot_name,
    model::Model,
    widgets::{action, muted, primary, rule, scroller},
    words::tr,
};
use crate::transfer::{Op, Pick};
use nsh_base::theme;
use nsh_core::prelude::*;
use std::collections::BTreeSet;

#[derive(Clone, PartialEq)]
pub struct Kit {
    pub name: String,
    troop: usize,
    /// 库存在前，其后是试穿但不在库存里的装备。
    items: Vec<usize>,
    stock: BTreeSet<usize>,
    worn: BTreeSet<usize>,
}

pub fn open(model: Model) {
    let Some(c) = model.current() else { return };
    let outfit = untracked(|| model.outfit.get());
    let (Some(id), Ok(plan)) = (outfit.troop, c.outfit(&outfit)) else {
        return;
    };
    let troop = &c.roster.troops[id];
    let worn: BTreeSet<_> = plan.worn.values().copied().collect();
    let mut items = vec![];
    for &i in troop.inventory.iter().chain(&worn) {
        if i < c.roster.items.len() && !items.contains(&i) {
            items.push(i);
        }
    }
    model.dialog.set(Some(Dialog::Kit(Kit {
        name: troop.name.clone(),
        troop: id,
        items,
        stock: troop.inventory.iter().copied().collect(),
        worn,
    })));
}

pub fn view(model: Model, kit: Kit) -> View {
    let Some(c) = model.current() else {
        return nsh_core::prelude::view();
    };
    let known = |set: &BTreeSet<usize>| -> BTreeSet<usize> {
        kit.items
            .iter()
            .copied()
            .filter(|i| set.contains(i))
            .collect()
    };
    let (stock, worn) = (known(&kit.stock), known(&kit.worn));
    let chosen = signal(stock.clone());
    let row = nsh_core::prelude::view;
    let preset = move |label: String, set: BTreeSet<usize>| {
        action(label, || false, move || chosen.set(set.clone()))
    };
    let mut list = row();
    for &id in &kit.items {
        let item = &c.roster.items[id];
        let models: Vec<_> = item.models.iter().map(|m| m.name.as_str()).collect();
        let on = move || chosen.with(|c| c.contains(&id));
        list = list.child(
            row()
                .flex_row()
                .items_center()
                .gap(px(12.))
                .px(px(18.))
                .py(px(7.))
                .role(AccessibilityRole::Checkbox)
                .label(item.name.clone())
                .accessibility_state(move || AccessibilityState {
                    selected: on(),
                    ..Default::default()
                })
                .hover(|s| s.bg(move || theme().secondary))
                .on_press(move || {
                    chosen.update(|c| {
                        if !c.remove(&id) {
                            c.insert(id);
                        }
                    });
                })
                .child(muted(move || if on() { "✓" } else { "＋" }.to_owned()).w(px(14.)))
                .child(muted(slot_name(item.slot).to_owned()).w(px(tr().common.slot_width)))
                .child(
                    row()
                        .flex_1()
                        .child(text(item.name.clone()).text_sm().number_of_lines(1))
                        .child(
                            muted(if models.is_empty() {
                                tr().kit.no_model.to_owned()
                            } else {
                                models.join(" · ")
                            })
                            .number_of_lines(1),
                        ),
                )
                .child(muted(
                    if kit.worn.contains(&id) {
                        tr().kit.worn
                    } else {
                        tr().kit.spare
                    }
                    .to_owned(),
                )),
        );
    }
    let order = kit.items.clone();
    let troop = kit.troop;
    row()
        .flex_shrink(1.)
        .child(
            row()
                .flex_row()
                .gap(px(6.))
                .px(px(14.))
                .py(px(8.))
                .child(preset((tr().kit.all_worn)(worn.len()), worn))
                .child(preset((tr().kit.all_stock)(stock.len()), stock))
                .child(preset(tr().common.clear.to_owned(), BTreeSet::new())),
        )
        .child(rule())
        .child(scroller().flex_shrink(1.).child(list))
        .child(rule())
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(14.))
                .px(px(18.))
                .py(px(12.))
                .child(muted(tr().kit.hint.to_owned()).flex_1())
                .child(primary(
                    move || (tr().kit.copy)(chosen.with(BTreeSet::len)),
                    move || chosen.with(|c| !c.is_empty()),
                    move || {
                        let picked = untracked(|| chosen.get());
                        let items = order.iter().copied().filter(|i| picked.contains(i));
                        let pick = Pick {
                            troop: Some(troop),
                            items: items.collect(),
                            ..Pick::default()
                        };
                        model.dialog.set(None);
                        model.copy(Op::Full, Some(pick));
                    },
                )),
        )
}
