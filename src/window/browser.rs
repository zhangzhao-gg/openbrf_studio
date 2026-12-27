/*
 * [INPUT]: 当前页面的记录与筛选条件
 * [OUTPUT]: 分页面搜索提示、资源列表与折叠筛选，选择与右键菜单交给 Model
 * [POS]: 窗口左栏
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    filter::{Filter, Page, Scope, exists, scopes, slot_name},
    model::{Library, Model},
    viewer::{CUBE, icon, tool},
    widgets::{action, choice, hint, muted, segments, text_entry},
    words::tr,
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
                String::new(),
            )
        }
        Page::Material => c.material(id).map_or_else(Default::default, |m| {
            (m.record.name.clone(), file(m.source), String::new())
        }),
        Page::Texture => {
            let t = &c.images[id];
            let from = t.source.map_or(tr().browser.unregistered.into(), file);
            let state = if t.file.is_some() {
                ""
            } else {
                tr().browser.no_file
            };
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
                format!(
                    "{} · #{id}",
                    faction.map_or(tr().common.no_faction, |f| &f.name)
                ),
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
        .h(move || {
            px(if model.page.get().is_asset() {
                38.
            } else {
                46.
            })
        })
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
        .child(dynamic(move || {
            let glyph = match model.page.get() {
                Page::Mesh => CUBE,
                Page::Material => "M10 2 18 6 10 10 2 6Z M2 10 10 14 18 10 M2 14 10 18 18 14",
                Page::Texture => "M2 3H18V17H2Z M2 14L7 9 11 13 14 10 18 14 M14 6v1",
                _ => return None,
            };
            Some(
                view()
                    .text_color(move || {
                        if on() {
                            theme().primary
                        } else {
                            theme().muted_foreground
                        }
                    })
                    .child(icon(glyph, 15.)),
            )
        }))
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
                .child(when(
                    move || !model.page.get().is_asset(),
                    move || muted(move || content.with(|c| c.1.clone())).number_of_lines(1),
                )),
        )
        .child(muted(move || content.with(|c| c.2.clone())).tabular_nums())
        .tooltip(
            view()
                .rounded(px(6.))
                .p(px(8.))
                .bg(move || theme().popover)
                .child(text(move || content.with(|c| format!("{}  ·  {}", c.0, c.1))).text_xs()),
        )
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
        }
    });
    view()
        .test_id("browser")
        .w(px(248.))
        .border_r_1()
        .border_color(move || theme().border)
        .bg(move || theme().card)
        .child(filters(model))
        .child(when(
            move || model.rows.with(Vec::is_empty),
            move || {
                muted(tr().common.no_match.to_owned())
                    .mt(px(16.))
                    .text_center()
            },
        ))
        .child(
            list(
                move || model.rows.with(Vec::len),
                move |at| row(model, move || at.index()),
            )
            .element_ref(&rows)
            .keyboard_taps(KeyboardTaps::Handled)
            .initial_scroll_index(first)
            .estimated_item_size(px(38.))
            .label(tr().browser.list)
            .flex_1(),
        )
}

fn filters(model: Model) -> View {
    const ANY: &str = "all";
    let page = move || model.page.get();
    let groups = move || {
        let (page, filter) = (page(), model.filter.get());
        let all = match page {
            Page::Item => tr().browser.any_kind,
            Page::Troop => tr().browser.any_faction,
            _ => tr().browser.any_package,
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
    let expanded = signal(false);
    let filtered = move || {
        model
            .filter
            .with(|f| f.scope != Scope::All || f.group.is_some() || f.lod)
    };
    view()
        .gap(px(9.))
        .px(px(12.))
        .pt(px(14.))
        .pb(px(6.))
        .child(when(
            move || page().is_asset(),
            move || {
                segments(
                    &[
                        (Page::Mesh, tr().common.mesh),
                        (Page::Material, tr().common.material),
                        (Page::Texture, tr().common.texture),
                    ],
                    page,
                    move |next| model.go(next, None),
                )
            },
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(4.))
                .child(
                    text_entry(tr().common.search, "")
                        .placeholder(move || {
                            match page() {
                                Page::Mesh => tr().browser.search_mesh,
                                Page::Material => tr().browser.search_material,
                                Page::Texture => tr().browser.search_texture,
                                Page::Item => tr().browser.search_item,
                                Page::Troop => tr().browser.search_troop,
                            }
                            .to_owned()
                        })
                        .value(move || model.filter.with(|f| f.query.clone()))
                        .flex_1()
                        .h(px(33.))
                        .on_change(move |value: &str| model.narrow(|f| f.query = value.to_owned())),
                )
                .child(tool(
                    tr().browser.filter,
                    "M2 6H6 M10 6H18 M6 4H10V8H6Z M2 14H11 M15 14H18 M11 12H15V16H11Z",
                    move || expanded.get() || filtered(),
                    move || expanded.update(|v| *v = !*v),
                )),
        )
        .child(when(
            move || expanded.get(),
            move || {
                view()
                    .gap(px(8.))
                    .child(dynamic(move || {
                        segments(
                            &scopes(page()),
                            move || model.filter.with(|f| f.scope),
                            move |scope| model.narrow(|f| (f.scope, f.group) = (scope, None)),
                        )
                    }))
                    .child(choice(
                        tr().browser.group,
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
                            action(
                                tr().browser.lod.to_owned(),
                                move || model.filter.with(|f| f.lod),
                                move || model.narrow(|f| f.lod = !f.lod),
                            )
                        },
                    ))
            },
        ))
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(5.))
                .h(px(28.))
                .child(muted(move || {
                    let scope = model.filter.with(|f| f.scope);
                    let label = scopes(page())
                        .iter()
                        .find(|s| s.0 == scope)
                        .map_or("", |p| p.1);
                    if scope == Scope::All {
                        page().title().to_owned()
                    } else {
                        label.to_owned()
                    }
                }))
                .child(muted(move || model.rows.with(Vec::len).to_string()).tabular_nums())
                .child(view().flex_1())
                .child(when(
                    move || page() == Page::Mesh,
                    move || selection_tools(model),
                )),
        )
}

fn selection_tools(model: Model) -> View {
    view()
        .flex_row()
        .items_center()
        .child(dynamic(move || {
            let chosen = model.selection.get();
            let count = model.library.with(|l| {
                let p = l.as_ref()?.families().place(&chosen)?;
                (!p.whole && p.level.parts.len() > 1).then_some(p.level.parts.len())
            })?;
            Some(
                action((tr().browser.whole)(count), || false, move || model.group())
                    .tooltip(hint(tr().browser.whole_hint)),
            )
        }))
        .child(when(
            move || model.selection.with(|s| s.explicit),
            move || {
                tool(
                    tr().browser.clear_selection,
                    "M5 5 15 15 M15 5 5 15",
                    || false,
                    move || model.clear(),
                )
                .h(px(24.))
                .px(px(4.))
            },
        ))
}
