/*
 * [INPUT]: 当前选择、穿戴方案与资源库
 * [OUTPUT]: 属性、换装、材质通道、可跳转的关联标签与折叠分组
 * [POS]: 窗口右栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    editor,
    filter::{Page, exists, kind_name, slot_name},
    mesh,
    model::{Library, Model},
    widgets::{action, choice, heading, hint, muted, rule},
};
use crate::{
    Material, Source,
    resources::{Reference, users},
};
use nsh_base::{SelectItem, theme};
use nsh_core::{element::ImageSrc, prelude::*};

const SLOTS: [&str; 9] = [
    "head", "body", "hands", "feet", "melee", "ranged", "ammo", "shield", "horse",
];
const CHANNELS: [&str; 5] = ["底色 A", "底色 B", "法线", "环境", "高光"];

pub fn fact(label: &str, value: String) -> View {
    view()
        .flex_row()
        .justify_between()
        .gap(px(12.))
        .tooltip(hint(&value))
        .child(muted(label.to_owned()))
        .child(
            text(value)
                .text_sm()
                .number_of_lines(1)
                .flex_shrink(1.)
                .selectable(true),
        )
}

pub fn link(label: String, press: impl Fn() + 'static) -> View {
    view()
        .py(px(3.))
        .role(AccessibilityRole::Link)
        .tooltip(hint(&label))
        .on_press(press)
        .hover(|s| s.opacity(0.75))
        .child(
            text(label)
                .text_sm()
                .number_of_lines(1)
                .text_color(move || theme().primary),
        )
}

pub fn section(title: &str) -> View {
    view()
        .gap(px(6.))
        .child(rule())
        .child(heading(title).mt(px(8.)))
}

pub fn origin(source: &Source) -> String {
    let from = if source.origin == "base" {
        "本体"
    } else {
        "模组"
    };
    match source.line {
        Some(line) => format!("{from} · module.ini L{line}"),
        None => format!("{from} · 核心包"),
    }
}

/// 贴图缩略图，在后台解码。
fn thumbnail(c: &Library, id: usize) -> View {
    const EDGE: u32 = 72;
    let shown = signal(None::<ImageSrc>);
    let c = c.clone();
    spawn(async move {
        let small = blocking(move || {
            let data = c.image_pixels(id, true).ok()?;
            let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
            let (w, h) = (word(0), word(4));
            let scale = w.max(h).div_ceil(EDGE).max(1);
            let (tw, th) = (w.div_ceil(scale), h.div_ceil(scale));
            let mut out = Vec::with_capacity((tw * th * 4) as usize);
            for y in 0..th {
                for x in 0..tw {
                    let at = 8 + ((y * scale * w + x * scale) * 4) as usize;
                    out.extend(&data[at..at + 4]);
                }
            }
            Some((tw, th, out))
        });
        if let Ok(Some((w, h, pixels))) = small.await {
            shown.set(Some(ImageSrc::rgba(w, h, pixels)));
        }
    });
    view()
        .size(px(36.))
        .rounded(px(4.))
        .overflow_hidden()
        .items_center()
        .justify_center()
        .bg(move || theme().background)
        .child(dynamic(move || {
            shown.get().map(|src| {
                image(src)
                    .size(px(36.))
                    .object_fit(nsh_core::ResizeMode::Contain)
            })
        }))
}

/// 材质的各个贴图通道。材质页点击换看，其他页点击跳转。
pub fn channels(model: Model, c: &Library, source: usize, material: &Material) -> View {
    let mut list = section("贴图通道");
    let browsing = model.page.get() == Page::Material;
    for (layer, (label, name)) in CHANNELS.iter().zip(&material.maps).enumerate() {
        if name.is_empty() || name.eq_ignore_ascii_case("none") {
            continue;
        }
        let found = c.image_named(source, name);
        let image = found.and_then(|id| c.frame_image(id, 0));
        let on = move || browsing && model.flat.with(|f| f.layer == layer);
        let mut row = view().flex_row().items_center().gap(px(10.));
        row = match image {
            Some(id) => row.child(thumbnail(c, id)),
            None => row.child(
                view()
                    .size(px(36.))
                    .rounded(px(4.))
                    .bg(move || theme().background),
            ),
        };
        let caption = view().flex_1().child(muted((*label).to_owned()));
        row = row.child(match found {
            Some(id) => caption.child(
                link(name.clone(), move || {
                    if browsing {
                        model.look(|f| (f.layer, f.frame, f.playing) = (layer, 0, false));
                    } else {
                        model.go(Page::Texture, Some(id));
                    }
                })
                .bg(move || {
                    if on() {
                        theme().accent
                    } else {
                        theme().accent.opacity(0.)
                    }
                }),
            ),
            None => caption.child(
                text(format!("{name} 未匹配"))
                    .text_sm()
                    .text_color(move || theme().destructive),
            ),
        });
        if let Some(id) = found.filter(|_| browsing) {
            row = row.child(
                action(
                    "↗".to_owned(),
                    || false,
                    move || {
                        model.go(Page::Texture, Some(id));
                    },
                )
                .label("打开贴图与引用")
                .tooltip(hint("打开贴图与引用")),
            );
        }
        list = list.child(row);
    }
    list
}

/// 标签只显示名称，同名记录可悬停核对编号。
fn tag(model: Model, page: Page, name: String, id: usize) -> View {
    view()
        .role(AccessibilityRole::Link)
        .tooltip(hint(&format!("{name}  ·  #{id}")))
        .max_w_full()
        .px(px(8.))
        .py(px(5.))
        .rounded(px(6.))
        .bg(move || theme().secondary)
        .hover(|s| {
            s.bg(move || theme().accent)
                .text_color(move || theme().primary)
        })
        .active(|s| s.opacity(0.75))
        .on_press(move || model.go(page, Some(id)))
        .child(text(name).text_xs().number_of_lines(1).flex_shrink(1.))
}

/// 短名称同行排列，长列表分批展开，避免一次构建几千个标签。
fn tags(rows: Vec<(String, usize)>, model: Model, page: Page) -> View {
    const STEP: usize = 8;
    let count = rows.len();
    let shown = signal(STEP);
    view()
        .flex_row()
        .flex_wrap()
        .gap(px(5.))
        .child(each(
            move || rows.iter().take(shown.get()).cloned().collect::<Vec<_>>(),
            |row| row.1,
            move |row, _| {
                let (name, id) = untracked(|| row.get());
                tag(model, page, name, id)
            },
        ))
        .child(when(
            move || count > STEP,
            move || {
                view()
                    .role(AccessibilityRole::Button)
                    .h(px(26.))
                    .px(px(7.))
                    .justify_center()
                    .rounded(px(6.))
                    .hover(|s| s.bg(move || theme().secondary))
                    .on_press(move || {
                        shown.update(|n| *n = if *n >= count { STEP } else { *n + STEP * 5 })
                    })
                    .child(
                        text(move || {
                            if shown.get() >= count {
                                "收起".into()
                            } else {
                                format!("+{} 更多", count - shown.get())
                            }
                        })
                        .text_xs()
                        .text_color(move || theme().primary),
                    )
            },
        ))
}

pub fn records(title: String, rows: Vec<(String, usize)>, model: Model, page: Page) -> View {
    view()
        .mt(px(6.))
        .gap(px(7.))
        .child(muted(format!("{title}  ·  {}", rows.len())))
        .child(tags(rows, model, page))
}

pub fn disclosure(
    title: &'static str,
    count: Option<usize>,
    open: Signal<bool>,
    content: impl Fn() -> View + 'static,
) -> View {
    view()
        .mt(px(4.))
        .gap(px(5.))
        .child(rule())
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .h(px(30.))
                .role(AccessibilityRole::Button)
                .label(title)
                .accessibility_state(move || AccessibilityState {
                    expanded: Some(open.get()),
                    ..Default::default()
                })
                .on_press(move || open.update(|v| *v = !*v))
                .hover(|s| s.text_color(move || theme().primary))
                .child(text(move || if open.get() { "▾" } else { "▸" }).text_xs())
                .child(text(title).text_sm().font_weight(FontWeight::SEMIBOLD))
                .child(view().flex_1())
                .child(muted(count.map(|n| n.to_string()).unwrap_or_default()).tabular_nums()),
        )
        .child(when(move || open.get(), content))
}

/// 反查得到的材质、网格、物品与兵种。
pub fn usage(model: Model, c: &Library, kind: Reference, name: &str) -> View {
    let mut list = section("使用位置");
    let found = match users(c, kind, name) {
        Ok(found) => found,
        Err(e) => return list.child(muted(format!("{e:#}"))),
    };
    let mut none = true;
    for (key, title, page) in [
        ("materials", "材质", Page::Material),
        ("meshes", "网格", Page::Mesh),
        ("items", "装备", Page::Item),
        ("troops", "兵种", Page::Troop),
    ] {
        let rows = found[key].as_array().map_or(&[][..], Vec::as_slice);
        // 反查的结果包含记录自己
        if rows.is_empty() || page == model.page.get() {
            continue;
        }
        let expanded = signal(none && rows.len() <= 12);
        none = false;
        let count = rows.len();
        let rows = rows.iter().map(|row| {
            let id = row["index"].as_u64().unwrap_or_default() as usize;
            (row["name"].as_str().unwrap_or_default().to_owned(), id)
        });
        let rows = rows.collect::<Vec<_>>();
        list = list.child(disclosure(title, Some(count), expanded, move || {
            tags(rows.clone(), model, page)
        }));
    }
    list.child(muted(
        if none {
            "未找到静态引用"
        } else {
            "按名称反查，包含同名候选。"
        }
        .to_owned(),
    ))
}

fn troop(model: Model, c: &Library, id: usize) -> View {
    let t = &c.roster.troops[id];
    let faction = c.roster.factions.get(t.faction);
    let faces = t.face[0] != t.face[1] && !t.face[1].chars().all(|d| d == '0');
    let mut tools = view().flex_row().gap(px(6.)).child(
        action(
            "换一套".to_owned(),
            || false,
            move || {
                model.dress(|s| {
                    s.seed = s.seed.wrapping_add(1);
                    s.overrides.clear();
                });
            },
        )
        .tooltip(hint("按库存中的可选装备生成另一套预览")),
    );
    if faces {
        tools = tools.child(action(
            move || {
                if model.outfit.with(|s| s.face == 1) {
                    "脸型 B"
                } else {
                    "脸型 A"
                }
                .to_owned()
            },
            move || model.outfit.with(|s| s.face == 1),
            move || model.dress(|s| s.face ^= 1),
        ));
    }
    let skin = c.roster.skins.get(t.skin).map(|s| body_name(&s.name));
    view()
        .gap(px(6.))
        .child(muted(t.id.clone()))
        .child(
            text(format!(
                "{}  ·  Lv.{}  ·  {}",
                faction.map_or("无阵营", |f| f.name.as_str()),
                t.level,
                skin.as_deref().unwrap_or("未知体型")
            ))
            .text_sm(),
        )
        .child(tools.child(action(
            "还原".to_owned(),
            || false,
            move || {
                model.dress(|s| {
                    s.overrides.clear();
                    s.hand = "auto".into();
                    (s.seed, s.face) = (0, 0);
                });
            },
        )))
}

fn body_name(name: &str) -> String {
    match name {
        "man" => "男性".into(),
        "woman" => "女性".into(),
        other => other.into(),
    }
}

fn item(model: Model, c: &Library, id: usize) -> View {
    let it = &c.roster.items[id];
    let wearers = c.roster.wearers(id);
    let names: Vec<_> = [
        SelectItem::new("none", "无试穿"),
        SelectItem::new("base", "基础体型"),
    ]
    .into_iter()
    .chain(
        wearers
            .iter()
            .map(|&i| SelectItem::new(i.to_string(), format!("{}  #{i}", c.roster.troops[i].name))),
    )
    .collect();
    let names = stored(names);
    let bodies: Vec<_> = c
        .roster
        .skins
        .iter()
        .enumerate()
        .map(|(i, s)| SelectItem::new(i.to_string(), body_name(&s.name)))
        .collect();
    let mut body = view().gap(px(6.)).child(muted(it.id.clone())).child(
        text(format!(
            "{}  ·  {:.2} kg  ·  {} 第纳尔",
            kind_name(it.kind),
            it.weight,
            it.price
        ))
        .text_sm(),
    );
    if it.armor != [0; 3] {
        body = body.child(fact(
            "护甲  头 / 身 / 腿",
            it.armor.map(|v| v.to_string()).join(" / "),
        ));
    }
    body = body.child(super::widgets::field(
        "试穿",
        choice(
            "试穿",
            move || names.get(),
            move || {
                model.outfit.with(|s| match (s.bare, s.wearer) {
                    (Some(true), _) => "none".to_owned(),
                    (_, Some(id)) => id.to_string(),
                    _ => "base".to_owned(),
                })
            },
            true,
            move |next| model.try_on(next),
        ),
    ));
    if bodies.len() > 1 && model.outfit.with(|s| s.bare != Some(true)) {
        let current = c.outfit(&model.outfit.get()).map_or(0, |o| o.skin);
        let bodies = stored(bodies);
        body = body.child(super::widgets::field(
            "体型",
            choice(
                "体型",
                move || bodies.get(),
                move || current.to_string(),
                false,
                move |next| {
                    let skin = next.parse().ok();
                    model.dress(|s| s.skin = skin);
                },
            ),
        ));
    }
    for m in &it.models {
        let role = match m.role {
            "default" => "默认模型",
            "inventory" => "库存模型",
            "projectile" => "飞行模型",
            "carry" => "背负模型",
            _ => "其他模型",
        };
        let mut parts = section(role);
        if m.parts.is_empty() {
            parts = parts.child(
                text(format!("{} 未匹配", m.name))
                    .text_sm()
                    .text_color(move || theme().destructive),
            );
        } else {
            let rows = m
                .parts
                .iter()
                .map(|&id| (c.meshes[id].record.name.clone(), id))
                .collect();
            parts = parts.child(tags(rows, model, Page::Mesh));
        }
        body = body.child(parts);
    }
    if !wearers.is_empty() {
        let users = wearers
            .into_iter()
            .map(|i| (c.roster.troops[i].name.clone(), i))
            .collect();
        body = body.child(records(
            "库存含此物品的兵种".into(),
            users,
            model,
            Page::Troop,
        ));
    }
    body
}

/// 每个部位的下拉框，兵种保证携带的类型用金色标出。
fn equipment(model: Model, c: &Library, plan: &crate::warband::Outfit) -> View {
    let selection = model.outfit.get();
    let sure = selection
        .troop
        .map_or(&[][..], |i| &c.roster.troops[i].guaranteed);
    let mut worn = view().gap(px(6.));
    for slot in SLOTS {
        let required = sure.contains(&slot);
        let mut own = plan.choices.get(slot).cloned().unwrap_or_default();
        own.sort_unstable();
        own.dedup();
        let current = plan.worn.get(slot).copied();
        let entry = |i: usize, group: &'static str| {
            let it = &c.roster.items[i];
            SelectItem::new(i.to_string(), format!("{}  #{i}", it.name)).group(group)
        };
        let others = c.roster.items.iter();
        let others = others.filter(|it| it.slot == slot && !own.contains(&it.index));
        let items: Vec<_> = std::iter::once(SelectItem::new("none", "未装备"))
            .chain(own.iter().map(|&i| entry(i, "库存")))
            .chain(others.map(|it| entry(it.index, "全部物品")))
            .collect();
        let items = stored(items);
        let label = text(slot_name(slot))
            .text_xs()
            .w(px(30.))
            .text_color(move || {
                if required {
                    theme().primary
                } else {
                    theme().muted_foreground
                }
            });
        let mut row = view()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .child(label)
            .child(view().flex_1().child(choice(
                slot_name(slot),
                move || items.get(),
                move || current.map_or("none".into(), |i| i.to_string()),
                true,
                move |next| {
                    let next = next.parse().ok();
                    model.dress(|s| {
                        s.overrides.insert(slot.to_owned(), next);
                    });
                },
            )));
        if let Some(id) = current {
            let it = &c.roster.items[id];
            row = row.tooltip(hint(&format!("{} · #{}", it.id, id))).child(
                action(
                    "↗".to_owned(),
                    || false,
                    move || model.go(Page::Item, Some(id)),
                )
                .w(px(30.))
                .px(px(0.))
                .label(format!("打开{}详情", slot_name(slot)))
                .tooltip(hint("打开装备详情")),
            );
        } else {
            row = row.child(view().w(px(30.)));
        }
        worn = worn.child(row);
    }
    if !sure.is_empty() {
        worn = worn.child(muted("金色标记为必带类型。试穿仅影响预览。".to_owned()));
    }
    worn
}

fn outfit(model: Model, c: &Library, kit_open: Signal<bool>, meshes_open: Signal<bool>) -> View {
    let selection = model.outfit.get();
    let Ok(plan) = c.outfit(&selection) else {
        return view();
    };
    let mut body = view().gap(px(6.));
    if let Some(id) = selection.troop {
        body = body.child(troop(model, c, id));
        let next = c.roster.troops[id].upgrades.iter();
        let next = next.filter_map(|&i| Some((c.roster.troops.get(i)?.name.clone(), i)));
        let next: Vec<_> = next.collect();
        if !next.is_empty() {
            body = body.child(records("可升级为".into(), next, model, Page::Troop));
        }
    }
    if let Some(id) = selection.item {
        body = body.child(item(model, c, id));
        // 单看装备时默认模型已列出分件，只有额外的镜像分件需要另列。
        if plan.bare
            && plan.parts.iter().all(|p| {
                c.roster.items[id]
                    .models
                    .iter()
                    .any(|m| m.parts.contains(&p.mesh))
            })
        {
            return body;
        }
    }
    let mut parts: Vec<(String, usize)> = vec![];
    for part in &plan.parts {
        if parts.iter().all(|p| p.1 != part.mesh) {
            parts.push((c.meshes[part.mesh].record.name.clone(), part.mesh));
        }
    }
    if !plan.bare {
        let title = if selection.overrides.is_empty() {
            "穿戴清单"
        } else {
            "穿戴清单 · 临时试穿"
        };
        let c = c.clone();
        body = body.child(disclosure(
            title,
            Some(plan.worn.len()),
            kit_open,
            move || equipment(model, &c, &plan),
        ));
    }
    if !parts.is_empty() {
        body = body.child(disclosure(
            "预览中的网格",
            Some(parts.len()),
            meshes_open,
            move || tags(parts.clone(), model, Page::Mesh),
        ));
    }
    body
}

fn texture(model: Model, c: &Library, id: usize) -> View {
    let t = &c.images[id];
    let mut body = view().gap(px(6.));
    body = match t.source {
        Some(source) => {
            let a = &c.summary.archives[source];
            body.child(fact("资源包", a.file.clone()))
                .child(muted(origin(a)))
        }
        None => body.child(fact("资源包", "独立 DDS 文件".into())),
    };
    if let Some(flags) = t.flags {
        body = body.child(fact("标志位", format!("{flags:#010X}")));
    }
    if t.frames.is_empty() {
        let place = |file: &String| {
            let from = if t.provider == Some("mod") {
                "模组"
            } else {
                "本体"
            };
            format!(
                "{from} / {} / {file}",
                t.folder.as_deref().unwrap_or("Textures")
            )
        };
        body = body.child(fact(
            "实际文件",
            t.file.as_ref().map_or("未匹配".into(), place),
        ));
    } else {
        body = body.child(fact(
            "贴图序列",
            format!("{} 帧，编号从 0 开始", t.frames.len()),
        ));
        let missing = t.frames.iter().enumerate();
        let missing: Vec<_> = missing
            .filter(|(_, f)| f.is_none())
            .map(|(i, _)| i.to_string())
            .collect();
        if !missing.is_empty() {
            body = body.child(
                text(format!("缺少帧 {}", missing.join("、")))
                    .text_sm()
                    .text_color(move || theme().destructive),
            );
        }
    }
    body.child(usage(model, c, Reference::Texture, &t.name))
}

fn material(model: Model, c: &Library, id: usize) -> View {
    let Some(m) = c.material(id) else {
        return view();
    };
    let (r, a) = (&m.record, &c.summary.archives[m.source]);
    view()
        .gap(px(6.))
        .child(fact("资源包", a.file.clone()))
        .child(muted(origin(a)))
        .child(fact("着色器", r.shader.clone()))
        .child(fact("标志位", format!("{:#010X}", r.flags)))
        .child(fact(
            "高光",
            r.specular.map(|v| format!("{v:.2}")).join(" "),
        ))
        .child(channels(model, c, m.source, r))
        .child(usage(model, c, Reference::Material, &r.name))
}

pub fn inspector(model: Model) -> View {
    // 切换试穿装备时保留用户展开的分组，兵种页默认显示穿戴。
    let troop_kit = signal(true);
    let item_kit = signal(false);
    let meshes = signal(false);
    let bounds = signal(false);
    let content = move || {
        if model.editing.get() {
            return editor::view(model);
        }
        let chosen = model.selection.get();
        let page = model.page.get();
        let library = model.library.get();
        let known = |c: &Library, id: usize| exists(c, page, id);
        let (Some(c), Some(id)) = (&library, chosen.current) else {
            return view();
        };
        if !known(c, id) {
            return view();
        }
        match page {
            Page::Mesh => mesh::view(model, c, &chosen, bounds),
            Page::Material => material(model, c, id),
            Page::Texture => texture(model, c, id),
            Page::Item => outfit(model, c, item_kit, meshes),
            Page::Troop => outfit(model, c, troop_kit, meshes),
        }
    };
    view()
        .test_id("inspector")
        .w(px(300.))
        .border_l_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .h(px(44.))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .px(px(14.))
                .child(
                    text(move || model.title())
                        .font_weight(FontWeight::SEMIBOLD)
                        .number_of_lines(1)
                        .flex_shrink(1.)
                        .text_color(move || theme().card_foreground),
                )
                .child(
                    muted(move || {
                        let id = model.selection.with(|s| s.current);
                        id.map(|i| format!("#{i}")).unwrap_or_default()
                    })
                    .tabular_nums(),
                ),
        )
        .child(
            scroll()
                .flex_1()
                .child(view().px(px(14.)).pb(px(18.)).child(dynamic(content))),
        )
}
