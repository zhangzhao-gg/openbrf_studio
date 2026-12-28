/*
 * [INPUT]: 工作区状态、当前选择、视口与桌面命令
 * [OUTPUT]: 顶栏、验收视图、按需打开的菜单与操作回执
 * [POS]: 主窗口的浏览与验收控件，不处理资源写入
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    agent,
    commands::Command,
    dialogs::Dialog,
    filter::Page,
    model::{self, Model},
    widgets::{action, hint, muted, primary},
    words::{say, tr},
};
use crate::viewport::{Mode, Orientation};
use nsh_base::theme;
use nsh_core::{
    element::desktop::{MenuItem, popup_menu},
    prelude::*,
};

pub const CUBE: &str =
    "M10 1.7 18 6 18 14 10 18.3 2 14 2 6Z M2 6 10 10.3 18 6 M10 10.3V18 M6 3.9 14 8.1";

/// 线性图标共享 20 点画布，由父控件决定颜色。
pub fn icon(path: &'static str, size: f32) -> impl IntoElement {
    let scale = size / 20.;
    canvas(
        Painter::new()
            .scale(scale, scale)
            .stroke_style_from_view(nsh_core::SvgPaint::CurrentColor)
            .line_width(1.55)
            .line_cap(nsh_core::canvas::LineCap::Round)
            .line_join(nsh_core::canvas::LineJoin::Round)
            .stroke_svg(path),
    )
    .size(px(size))
    .pointer_events(PointerEvents::None)
}

pub fn tool(
    label: &'static str,
    path: &'static str,
    on: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    view()
        .role(AccessibilityRole::Button)
        .label(label)
        .tooltip(hint(label))
        .h(px(32.))
        .px(px(9.))
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(7.))
        .accessibility_state(move || AccessibilityState {
            selected: on(),
            ..Default::default()
        })
        .text_color(move || {
            if on() {
                theme().primary
            } else {
                theme().foreground
            }
        })
        .bg(move || {
            if on() {
                theme().accent
            } else {
                theme().accent.opacity(0.)
            }
        })
        .hover(|s| s.bg(move || theme().accent))
        .active(|s| s.opacity(0.7))
        .on_press(press)
        .child(icon(path, 17.))
}

fn divider() -> View {
    view()
        .w(px(1.))
        .h(px(17.))
        .mx(px(4.))
        .bg(move || theme().input)
}

fn more(model: Model) {
    use Command::*;
    let item = move |cmd: Command| MenuItem::new(cmd.title()).on_select(move || model.run(cmd));
    let info = MenuItem::new(tr().viewer.overview).on_select(move || {
        if let Some(c) = model.current() {
            model
                .dialog
                .set(Some(Dialog::notice(&c.summary.module, model::overview(&c))));
        }
    });
    drop(popup_menu(vec![
        item(Open),
        item(OpenAnother),
        item(Relink),
        item(Reload),
        MenuItem::separator(),
        info,
        item(Check),
        item(Export),
        MenuItem::submenu(tr().viewer.edit, model.menu()),
        MenuItem::separator(),
        MenuItem::submenu(tr().viewer.language, model.languages()),
        MenuItem::new(tr().viewer.agent).on_select(move || agent::open(model)),
    ]));
}

pub fn header(model: Model) -> View {
    let page = move |label: &'static str, own: fn(Page) -> bool, target: fn(Model) -> Page| {
        let on = move || own(model.page.get());
        action(label.to_owned(), on, move || {
            if !untracked(on) {
                model.go(untracked(|| target(model)), None);
            }
        })
        .h(px(32.))
        .px(px(15.))
    };
    let troubles = move || {
        model.library.with(|l| {
            l.as_ref().map_or(vec![], |c| {
                c.summary
                    .warnings
                    .iter()
                    .chain(&c.summary.missing)
                    .map(|w| say(w))
                    .collect::<Vec<_>>()
            })
        })
    };
    view()
        .h(px(56.))
        .flex_row()
        .items_center()
        .gap(px(6.))
        .px(px(16.))
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(9.))
                .mr(px(14.))
                .text_color(move || theme().primary)
                .child(icon(CUBE, 24.))
                .child(
                    text("OpenBRF Studio")
                        .font_weight(FontWeight::BOLD)
                        .text_color(move || theme().card_foreground),
                ),
        )
        .child(when(
            move || model.library.with(Option::is_some),
            move || {
                view()
                    .flex_row()
                    .flex_1()
                    .items_center()
                    .gap(px(4.))
                    .child(page(tr().common.troop, |p| p == Page::Troop, |_| Page::Troop))
                    .child(page(tr().common.item, |p| p == Page::Item, |_| Page::Item))
                    .child(page(tr().viewer.assets, Page::is_asset, |m| m.asset.get()))
                    .child(divider())
                    .child(
                        muted(move || {
                            model.library.with(|l| {
                                l.as_ref()
                                    .map(|c| c.summary.module.clone())
                                    .unwrap_or_default()
                            })
                        })
                        .number_of_lines(1)
                        .flex_1()
                        .ml(px(6.)),
                    )
                    .child(when(
                        move || !troubles().is_empty(),
                        move || {
                            action(
                                move || (tr().viewer.notices)(troubles().len()),
                                || true,
                                move || {
                                    let body = untracked(troubles).join("\n");
                                    model.dialog.set(Some(Dialog::notice(tr().viewer.notices_title, body)));
                                },
                            )
                        },
                    ))
                    .child(
                        primary(
                            || tr().viewer.copy_agent.to_owned(),
                            move || !model.opening.get(),
                            move || model.run(Command::Agent),
                        )
                        .h(px(32.))
                        .mr(px(5.))
                        .tooltip(hint(tr().viewer.copy_agent_hint)),
                    )
                    .child(tool(
                        tr().viewer.more,
                        "M2 10a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M9 10a1 1 0 1 0 2 0a1 1 0 1 0 -2 0 M16 10a1 1 0 1 0 2 0a1 1 0 1 0 -2 0",
                        || false,
                        move || more(model),
                    ))
            },
        ))
}

fn view_menu(model: Model) {
    let (grid, origin, orientation) = model.stage().read(|s| (s.grid, s.origin, s.orientation));
    let mut items = vec![];
    if untracked(|| model.page.get()) == Page::Mesh {
        for (title, mode) in [
            (tr().viewer.standard, Orientation::Standard),
            (tr().viewer.helmet, Orientation::Helmet),
            (tr().viewer.side_weapon, Orientation::Side),
        ] {
            items.push(
                MenuItem::new(title)
                    .checked(orientation == mode)
                    .on_select(move || model.orient(mode)),
            );
        }
    } else {
        for (title, angle) in [
            (tr().viewer.front, 0.),
            (tr().viewer.side, 90.),
            (tr().viewer.back, 180.),
            (tr().viewer.slant, -45.),
        ] {
            items.push(MenuItem::new(title).on_select(move || model.frame(angle)));
        }
    }
    items.push(MenuItem::separator());
    items.push(
        MenuItem::new(tr().viewer.grid)
            .checked(grid)
            .on_select(move || model.stage().update(|s| s.grid = !s.grid)),
    );
    items.push(
        MenuItem::new(tr().viewer.origin)
            .checked(origin)
            .on_select(move || {
                model.stage().update(|s| {
                    s.origin = !s.origin;
                    s.reframe = Some(0.);
                })
            }),
    );
    drop(popup_menu(items));
}

fn modes(model: Model) -> View {
    let active = signal(model.stage().read(|s| s.mode));
    let mut row = view().flex_row().gap(px(2.));
    for (mode, label, path) in [
        (Mode::Map, tr().viewer.map, CUBE),
        (
            Mode::Clay,
            tr().viewer.clay,
            "M18 10A8 8 0 1 1 2 10A8 8 0 1 1 18 10ZM6 9Q7 6 10 6",
        ),
        (
            Mode::Wire,
            tr().viewer.wire,
            "M10 2 18 6 18 14 10 18 2 14 2 6Z M2 6 10 18 18 6 2 6 M2 14 10 2 18 14 2 14",
        ),
    ] {
        row = row.child(
            tool(
                label,
                path,
                move || active.get() == mode,
                move || {
                    active.set(mode);
                    model.stage().update(|s| s.mode = mode);
                },
            )
            .child(text(label).text_sm()),
        );
    }
    row
}

pub fn dock(model: Model) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(2.))
        .p(px(5.))
        .rounded(px(12.))
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().background.opacity(0.96))
        .shadow_md()
        .child(modes(model))
        .child(divider())
        .child(when(
            move || model.playback.with(|p| p.actor),
            move || {
                view()
                    .flex_row()
                    .items_center()
                    .child(
                        action(
                            move || {
                                if model.pinned.with(Option::is_some) {
                                    tr().viewer.unpin
                                } else {
                                    tr().viewer.pin
                                }
                                .to_owned()
                            },
                            move || model.pinned.with(Option::is_some),
                            move || model.pin(),
                        )
                        .tooltip(hint(tr().viewer.pin_hint)),
                    )
                    .child(action(
                        tr().viewer.actions.to_owned(),
                        move || model.timeline.get(),
                        move || model.timeline.update(|v| *v = !*v),
                    ))
                    .child(divider())
            },
        ))
        .child(when(
            move || !matches!(model.page.get(), Page::Material | Page::Texture),
            move || {
                action(
                    tr().bones.show,
                    move || model.rigged.get(),
                    move || model.toggle_bones(),
                )
                .tooltip(hint(tr().bones.show_hint))
            },
        ))
        .child(tool(
            tr().viewer.angles,
            "M1.5 10Q10 -3 18.5 10Q10 23 1.5 10ZM13 10A3 3 0 1 1 7 10A3 3 0 1 1 13 10Z",
            || false,
            move || view_menu(model),
        ))
        .child(tool(
            tr().viewer.reframe,
            "M7 3H3V7M13 3H17V7M3 13V17H7M17 13V17H13 M7 7H13V13H7Z",
            || false,
            move || model.frame(untracked(|| model.angle.get())),
        ))
}

pub fn caption(model: Model) -> View {
    let name = move || {
        let chosen = model.selection.get();
        if model.page.get() == Page::Mesh
            && chosen.ids.len() > 1
            && let Some(family) = model.library.with(|l| {
                let p = l.as_ref()?.families().place(&chosen)?;
                p.same_level.then(|| p.family.name.clone())
            })
        {
            return family;
        }
        model.title()
    };
    let title = move || {
        model.pinned.with(|p| match p {
            Some(left) => format!("{left}    /    {}", name()),
            None => name(),
        })
    };
    view()
        .absolute()
        .top(px(16.))
        .left(px(20.))
        .right(px(16.))
        .flex_row()
        .items_center()
        .gap(px(10.))
        .pointer_events(PointerEvents::BoxNone)
        .child(
            text(title)
                .font_weight(FontWeight::SEMIBOLD)
                .number_of_lines(1)
                .text_color(move || theme().card_foreground)
                .flex_shrink(1.)
                .pointer_events(PointerEvents::None),
        )
        .child(when(
            move || model.selection.with(|s| s.ids.len() > 1),
            move || muted(move || (tr().viewer.parts)(model.selection.with(|s| s.ids.len()))),
        ))
        .child(view().flex_1().pointer_events(PointerEvents::None))
        .child(when(
            move || !model.editing.get(),
            move || {
                view()
                    .flex_row()
                    .gap(px(4.))
                    .child(tool(
                        tr().viewer.focus,
                        "M7 6 3 10 7 14 M13 6 17 10 13 14 M3 3H17V17H3Z",
                        move || model.focus_mode.get(),
                        move || model.toggle_focus(),
                    ))
                    .child(
                        tool(
                            tr().viewer.details,
                            "M2 3H18V17H2Z M12 3V17",
                            move || model.details.get() && !model.focus_mode.get(),
                            move || model.toggle_details(),
                        )
                        .child(text(tr().viewer.details).text_sm()),
                    )
            },
        ))
}

pub fn feedback(model: Model) -> View {
    effect(move || {
        let note = model.status.get();
        if note.is_empty() || model.opening.get() {
            return;
        }
        let hide = spawn(async move {
            timer(std::time::Duration::from_secs(4)).await;
            if model.status.get() == note {
                model.status.set(String::new());
            }
        });
        cleanup(move || hide.cancel());
    });
    view()
        .absolute()
        .top(px(68.))
        .left(px(12.))
        .right(px(12.))
        .items_center()
        .pointer_events(PointerEvents::None)
        .child(when(
            move || model.status.with(|s| !s.is_empty()),
            move || {
                view()
                    .rounded(px(8.))
                    .px(px(14.))
                    .py(px(9.))
                    .bg(move || theme().popover)
                    .border_1()
                    .border_color(move || theme().input)
                    .shadow_md()
                    .child(
                        text(move || model.status.get())
                            .text_sm()
                            .number_of_lines(2),
                    )
            },
        ))
}
