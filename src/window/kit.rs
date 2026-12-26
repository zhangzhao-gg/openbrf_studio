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
    widgets::{action, muted, primary, rule},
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
                .child(muted(slot_name(item.slot).to_owned()).w(px(32.)))
                .child(
                    row()
                        .flex_1()
                        .child(text(item.name.clone()).text_sm().number_of_lines(1))
                        .child(
                            muted(if models.is_empty() {
                                "未声明模型".to_owned()
                            } else {
                                models.join(" · ")
                            })
                            .number_of_lines(1),
                        ),
                )
                .child(muted(
                    if kit.worn.contains(&id) {
                        "穿戴中"
                    } else {
                        "备选"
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
                .child(preset(format!("当前穿戴 · {}", worn.len()), worn))
                .child(preset(format!("全部库存 · {}", stock.len()), stock))
                .child(preset("清空".to_owned(), BTreeSet::new())),
        )
        .child(rule())
        .child(scroll().flex_shrink(1.).child(list))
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
                        "复制模型分件、已有 LOD、材质及 DDS。物品和兵种定义由你的 Agent 按需添加。"
                            .to_owned(),
                    )
                    .flex_1(),
                )
                .child(primary(
                    move || format!("完整复制 {} 件装备的资源", chosen.with(BTreeSet::len)),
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
