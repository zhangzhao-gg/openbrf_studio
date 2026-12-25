/*
 * [INPUT]: 当前页面的记录与筛选条件
 * [OUTPUT]: 可搜索的虚拟列表，选择与右键菜单交给 Model
 * [POS]: 窗口左栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    filter::{Filter, Page, exists, scopes, slot_name},
    model::{Library, Model},
    widgets::{action, choice, entry, hint, muted, segments},
};
use nsh_base::{SelectItem, theme};
use nsh_core::{element::desktop::popup_menu, prelude::*};

/// 一行的主标题、副标题和右侧文字。
fn describe(c: &Library, page: Page, id: usize) -> (String, String, String) {
    let file = |source: usize| c.summary.archives[source].file.clone();
    match page {
        Page::Mesh => {
            let m = &c.meshes[id];
            let r = &m.record;
            (
                r.name.clone(),
                format!("{} · {}", file(m.source), r.material),
                r.triangles.to_string(),
            )
        }
        Page::Material => c.material(id).map_or_else(Default::default, |m| {
            (
                m.record.name.clone(),
                file(m.source),
                m.record.shader.clone(),
            )
        }),
        Page::Texture => {
            let t = &c.images[id];
            let from = t.source.map_or("未注册的文件".into(), file);
            let state = if t.file.is_some() { "" } else { "缺文件" };
            (t.name.clone(), from, state.into())
        }
        Page::Item => {
            let it = &c.roster.items[id];
            (
                it.name.clone(),
                format!("{} · #{id}", slot_name(it.slot)),
                String::new(),
            )
        }
        Page::Troop => {
            let t = &c.roster.troops[id];
            let faction = c.roster.factions.get(t.faction);
            (
                t.name.clone(),
                format!("{} · #{id}", faction.map_or("无阵营", |f| &f.name)),
                format!("Lv.{}", t.level),
            )
        }
    }
}

fn row(model: Model, at: impl Fn() -> usize + Copy + 'static) -> View {
    let id = move || model.rows.with(|r| r.get(at()).copied());
    let content = computed(move || {
        model.library.with(|l| match (l, id()) {
            (Some(c), Some(id)) if exists(c, model.page.get(), id) => {
                describe(c, model.page.get(), id)
            }
            _ => Default::default(),
        })
    });
    let on = move || id().is_some_and(|id| model.selection.with(|s| s.ids.contains(&id)));
    let focused = move || model.selection.with(|s| s.current == id());
    view()
        .h(px(46.))
        .flex_row()
        .items_center()
        .gap(px(8.))
        .px(px(14.))
        .border_l_1()
        .border_color(move || {
            if on() {
                theme().primary
            } else {
                theme().primary.opacity(0.)
            }
        })
        .bg(move || {
            if on() {
                // 多选时属性栏显示的一件颜色更深
                theme().primary.opacity(if focused() { 0.2 } else { 0.1 })
            } else {
                theme().primary.opacity(0.)
            }
        })
        .hover(|s| s.bg(move || theme().secondary))
        .on_press(move |e: &PressEvent| {
            if let Some(id) = untracked(id) {
                let keys = e.modifiers;
                // 焦点留在搜索框时，快捷键会被当作文字
                dismiss_keyboard();
                model.click(id, keys.shift, keys.cmd || keys.ctrl);
            }
        })
        .on_context_menu(move |_: &ContextMenuEvent| {
            if let Some(id) = untracked(id) {
                if !untracked(on) {
                    model.click(id, false, false);
                }
                drop(popup_menu(model.menu()));
            }
        })
        .child(when(
            move || faction(model, id()).is_some(),
            move || {
                view()
                    .size(px(8.))
                    .rounded_full()
                    .bg(move || faction(model, id()).map_or(theme().muted_foreground, Into::into))
            },
        ))
        .child(
            view()
                .flex_1()
                .gap(px(1.))
                .child(
                    text(move || content.with(|c| c.0.clone()))
                        .text_sm()
                        .number_of_lines(1)
                        .text_color(move || {
                            if on() {
                                theme().primary
                            } else {
                                theme().card_foreground
                            }
                        }),
                )
                .child(muted(move || content.with(|c| c.1.clone())).number_of_lines(1)),
        )
        .child(muted(move || content.with(|c| c.2.clone())).tabular_nums())
}

/// 兵种所属阵营的颜色。
fn faction(model: Model, id: Option<usize>) -> Option<Hsla> {
    let id = id.filter(|_| model.page.get() == Page::Troop)?;
    model.library.with(|l| {
        let r = &l.as_ref()?.roster;
        let color = &r.factions.get(r.troops.get(id)?.faction)?.color;
        let hex = u32::from_str_radix(color.trim_start_matches('#'), 16).ok()?;
        Some(rgb(hex).into())
    })
}

pub fn browser(model: Model) -> View {
    let rows = element_ref();
    // 列表建好之前还不能滚动，首次定位交给列表自己完成
    let first = untracked(|| model.reveal.get()).unwrap_or(0);
    effect(move || {
        if let Some(at) = model.reveal.get() {
            rows.scroll_to_index(at as u32, percentage(0.3), px(0.), false);
            model.reveal.set(None);
        }
    });
    view()
        .test_id("browser")
        .w(px(280.))
        .border_r_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(
            view()
                .h(px(44.))
                .flex_row()
                .items_center()
                .gap(px(8.))
                .pl(px(14.))
                .pr(px(8.))
                .child(
                    text(move || model.page.get().title())
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD),
                )
                .child(
                    muted(move || model.rows.with(Vec::len).to_string())
                        .tabular_nums()
                        .flex_1(),
                )
                .child(action(
                    "编辑 ▾".to_owned(),
                    || false,
                    move || {
                        drop(popup_menu(model.menu()));
                    },
                )),
        )
        .child(filters(model))
        .child(
            list(
                move || model.rows.with(Vec::len),
                move |at| row(model, move || at.index()),
            )
            .element_ref(&rows)
            .initial_scroll_index(first)
            .estimated_item_size(px(46.))
            .label("资源列表")
            .flex_1(),
        )
}

fn filters(model: Model) -> View {
    const ANY: &str = "all";
    let page = move || model.page.get();
    let groups = move || {
        let (page, filter) = (page(), model.filter.get());
        let all = match page {
            Page::Item => "全部类型",
            Page::Troop => "全部阵营",
            _ => "所有资源包",
        };
        let found = model.library.with(|l| {
            l.as_ref().map_or(vec![], |c| {
                Filter {
                    query: String::new(),
                    ..filter
                }
                .groups(c, page)
            })
        });
        std::iter::once(SelectItem::new(ANY, all))
            .chain(
                found
                    .into_iter()
                    .map(|(g, name)| SelectItem::new(g.to_string(), name)),
            )
            .collect::<Vec<_>>()
    };
    let query = signal(String::new());
    // 页面切换和定位会改写关键词，文本框随之更新
    effect(move || query.set(model.filter.with(|f| f.query.clone())));
    view()
        .gap(px(8.))
        .px(px(12.))
        .pb(px(10.))
        .child(when(
            move || page().is_asset(),
            move || {
                segments(
                    &[
                        (Page::Mesh, "网格"),
                        (Page::Material, "材质"),
                        (Page::Texture, "贴图"),
                    ],
                    page,
                    move |next| model.go(next, None),
                )
            },
        ))
        .child(dynamic(move || {
            segments(
                scopes(page()),
                move || model.filter.with(|f| f.scope),
                move |scope| model.narrow(|f| (f.scope, f.group) = (scope, None)),
            )
        }))
        .child(
            entry("搜索", query, "搜索名称、ID、BRF 或 #编号").on_change(move |value: &str| {
                let value = value.to_owned();
                model.narrow(|f| f.query = value);
            }),
        )
        .child(choice(
            "资源包、类型或阵营",
            groups,
            move || {
                let group = model.filter.with(|f| f.group);
                group.map_or(ANY.to_owned(), |g| g.to_string())
            },
            true,
            move |next| {
                let group = next.parse().ok();
                model.narrow(|f| f.group = group);
            },
        ))
        .child(when(
            move || page() == Page::Mesh,
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .child(action(
                        "包含 LOD".to_owned(),
                        move || model.filter.with(|f| f.lod),
                        move || model.narrow(|f| f.lod = !f.lod),
                    ))
                    .child(view().flex_1())
                    .child(dynamic(move || {
                        let chosen = model.selection.get();
                        let parts = model.library.with(|l| {
                            let place = l.as_ref()?.families().place(&chosen)?;
                            Some((place.level.parts.len(), place.whole))
                        });
                        let (count, whole) = parts.filter(|p| p.0 > 1)?;
                        let label = if whole { "已选整组" } else { "选整组" };
                        Some(
                            action(
                                format!("{label} · {count}"),
                                move || whole,
                                move || {
                                    model.group();
                                },
                            )
                            .tooltip(hint("选择同一个 BRF、同一精度的所有分件（G）")),
                        )
                    }))
                    .child(when(
                        move || model.selection.with(|s| s.explicit),
                        move || {
                            action("清空".to_owned(), || false, move || model.clear())
                                .tooltip(hint("清空所有已选网格"))
                        },
                    ))
            },
        ))
}
