/*
 * [INPUT]: 选中的网格、材质定义和精度层级
 * [OUTPUT]: 双列统计、可折叠的 XYZ 坐标表、精度与分件切换、材质来源和使用位置
 * [POS]: 右栏的网格浏览与分件检查
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    filter::Page,
    inspector::{channels, disclosure, fact, link, origin, records, section, usage},
    model::{Library, Model},
    selection::Selection,
    widgets::{action, choice, field, hint, muted},
};
use crate::{resources::Reference, viewport::Draft};
use nsh_base::{SelectItem, theme};
use nsh_core::prelude::*;
use std::collections::BTreeSet;

fn precision(lod: Option<u32>) -> String {
    lod.map_or("原模".into(), |n| format!("LOD {n}"))
}

/// 选中网格的合并范围：最小、最大。
fn extent(c: &Library, ids: &[usize]) -> Option<([f32; 3], [f32; 3])> {
    ids.iter()
        .filter_map(|&i| c.meshes[i].record.bounds.as_ref())
        .map(|b| (b.min, b.max))
        .reduce(|a, b| {
            let pick = |f: fn(f32, f32) -> f32, a: [f32; 3], b: [f32; 3]| {
                std::array::from_fn(|i| f(a[i], b[i]))
            };
            (pick(f32::min, a.0, b.0), pick(f32::max, a.1, b.1))
        })
}

fn stat(label: &str, value: impl ToString) -> View {
    nsh_core::prelude::view()
        .flex_1()
        .flex_row()
        .items_center()
        .justify_between()
        .bg(move || theme().background)
        .rounded(px(6.))
        .px(px(9.))
        .h(px(34.))
        .child(muted(label.to_owned()))
        .child(
            text(value.to_string())
                .text_sm()
                .tabular_nums()
                .font_weight(FontWeight::SEMIBOLD),
        )
}

fn coordinates(min: [f32; 3], max: [f32; 3]) -> View {
    let line = |title: &str, values: [String; 3]| {
        let mut row = nsh_core::prelude::view()
            .flex_row()
            .items_center()
            .child(muted(title.to_owned()).w(px(36.)));
        for value in values {
            row = row.child(
                text(value)
                    .text_xs()
                    .text_right()
                    .tabular_nums()
                    .flex_1()
                    .selectable(true),
            );
        }
        row
    };
    let mix = |f: fn(f32, f32) -> f32| std::array::from_fn(|i| f(min[i], max[i]));
    let mut table = nsh_core::prelude::view()
        .gap(px(5.))
        .child(line("", ["X", "Y", "Z"].map(str::to_owned)));
    for (title, values) in [
        ("尺寸", mix(|a, b| b - a)),
        ("中心", mix(|a, b| (a + b) / 2.)),
        ("最小", min),
        ("最大", max),
    ] {
        table = table.child(line(title, values.map(|v| format!("{v:.4}"))));
    }
    table
}

pub fn view(model: Model, c: &Library, chosen: &Selection, bounds: Signal<bool>) -> View {
    let row = nsh_core::prelude::view;
    let ids = &chosen.ids;
    let Some(id) = chosen.current else {
        return row();
    };
    let m = &c.meshes[id];
    let r = &m.record;
    let many = ids.len() > 1;
    let sum = |count: fn(&crate::Mesh) -> u32| -> u32 {
        ids.iter().map(|&i| count(&c.meshes[i].record)).sum()
    };
    let source = &c.summary.archives[m.source];
    let mut body = row().gap(px(6.));
    let files: BTreeSet<_> = ids.iter().map(|&i| c.meshes[i].source).collect();
    body = if files.len() > 1 {
        body.child(fact("资源包", format!("{} 个 BRF", files.len())))
    } else {
        body.child(fact("资源包", source.file.clone()))
            .child(muted(origin(source)))
    };
    body = body.child(
        row()
            .flex_row()
            .gap(px(6.))
            .child(stat("顶点", sum(|m| m.vertices)))
            .child(stat("三角面", sum(|m| m.triangles))),
    );
    if many {
        let materials: BTreeSet<_> = ids
            .iter()
            .map(|&i| c.meshes[i].record.material.to_lowercase())
            .collect();
        body = body.child(
            row()
                .flex_row()
                .gap(px(6.))
                .child(stat("已选分件", ids.len()))
                .child(stat("材质名", materials.len())),
        );
    } else {
        let mut extra = vec![format!("位置点 {}", r.points)];
        if r.bones > 0 {
            extra.push(format!("蒙皮骨骼 {}", r.bones));
        }
        if r.morphs > 0 {
            extra.push(format!("形变帧 {}", r.morphs));
        }
        body = body.child(muted(extra.join("  ·  ")));
    }
    if let Some((min, max)) = extent(c, ids) {
        let title = if many {
            "整体范围 · XYZ"
        } else {
            "空间范围 · XYZ"
        };
        body = body.child(disclosure(title, None, bounds, move || {
            coordinates(min, max)
        }));
    }
    if let Some(control) = levels(model, c, chosen) {
        body = body.child(control);
    }
    if many {
        let name = |i: usize| format!("{}  #{i}", c.meshes[i].record.name);
        let parts = ids.iter().map(|&i| SelectItem::new(i.to_string(), name(i)));
        let parts = stored(parts.collect::<Vec<_>>());
        let picker = choice(
            "当前分件",
            move || parts.get(),
            move || id.to_string(),
            true,
            move |next| {
                if let Ok(id) = next.parse() {
                    model.focus(id);
                }
            },
        );
        let isolate = action("仅看当前".to_owned(), || false, move || model.isolate())
            .tooltip(hint("仅保留当前分件，恢复单件编辑（Esc）"));
        body = body.child(
            row()
                .flex_row()
                .gap(px(6.))
                .items_center()
                .child(row().flex_1().tooltip(hint("当前分件")).child(picker))
                .child(isolate),
        );
    }
    body = body.child(material(model, c, id));
    let uses = c.roster.items.iter().filter(|it| {
        let mut parts = it.models.iter().flat_map(|m| &m.parts);
        parts.any(|id| ids.contains(id))
    });
    let uses: Vec<_> = uses.map(|it| (it.name.clone(), it.index)).collect();
    if many && !uses.is_empty() {
        return body.child(records(
            "使用这些分件的装备".into(),
            uses,
            model,
            Page::Item,
        ));
    }
    body.child(usage(model, c, Reference::Mesh, &format!("#{id}")))
}

fn levels(model: Model, c: &Library, chosen: &Selection) -> Option<View> {
    let families = c.families();
    let place = families.place(chosen)?;
    if !place.same_level || place.family.levels.len() < 2 {
        return None;
    }
    let mut items = vec![];
    let mut current = 0;
    for (i, level) in place.family.levels.iter().enumerate() {
        if std::ptr::eq(level, place.level) {
            current = i;
        }
        let name = precision(level.lod);
        items.push(match families.at_level(chosen, level) {
            Some(next) => SelectItem::new(i.to_string(), format!("{name} · {} 件", next.ids.len())),
            None => SelectItem::new(i.to_string(), format!("{name} · 缺少对应分件")).disabled(true),
        });
    }
    let items = stored(items);
    Some(field(
        "模型精度",
        choice(
            "模型精度",
            move || items.get(),
            move || current.to_string(),
            false,
            move |next| {
                if let Ok(index) = next.parse() {
                    model.level(index);
                }
            },
        ),
    ))
}

/// 当前分件使用的材质定义，同名定义可以逐份换看。
fn material(model: Model, c: &Library, id: usize) -> View {
    let m = &c.meshes[id];
    let name = &m.record.material;
    let found = c.candidates(m.source, name);
    let part = section("材质");
    if found.is_empty() {
        return part.child(
            text(format!("{name} 未找到定义"))
                .text_sm()
                .text_color(move || theme().destructive),
        );
    }
    let chosen = model.draft.with(|d| match &d.material {
        Some((mesh, _, index)) if *mesh == id => *index,
        _ => 0,
    });
    let shown = &found[chosen.min(found.len() - 1)];
    // 候选借用资源库中的同一份名称，据此找回编号
    let index = c
        .materials()
        .position(|e| std::ptr::eq(e.record.name.as_str(), shown.name));
    let mut body = part;
    body = match index {
        Some(index) => body.child(link(name.clone(), move || {
            model.go(Page::Material, Some(index));
        })),
        None => body.child(text(name.clone()).text_sm()),
    };
    if found.len() > 1 {
        let items: Vec<_> = found
            .iter()
            .enumerate()
            .map(|(i, m)| SelectItem::new(i.to_string(), format!("{} · {}", i + 1, m.source.file)))
            .collect();
        let items = stored(items);
        let name = name.clone();
        body = body
            .child(field(
                "同名定义",
                choice(
                    "同名定义",
                    move || items.get(),
                    move || chosen.to_string(),
                    false,
                    move |next| {
                        let index = next.parse().unwrap_or(0);
                        model.try_out(Draft {
                            material: (index > 0).then(|| (id, name.clone(), index)),
                            ..Draft::default()
                        });
                    },
                ),
            ))
            .child(muted("有多份同名定义，可切换预览。".to_owned()));
    } else {
        body = body.child(fact("定义来源", shown.source.file.clone()));
    }
    body = body.child(fact("着色器", shown.shader.to_owned()));
    match index.and_then(|i| c.material(i)) {
        Some(entry) => body.child(channels(model, c, m.source, &entry.record)),
        None => body,
    }
}
