/*
 * [INPUT]: 标题、选项与回调
 * [OUTPUT]: 按钮、受控输入框、下拉框、分段选择和小标题
 * [POS]: 各面板共用的控件外观
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::words::tr;
use nsh_base::{SelectEntry, SelectItem, input, select, theme};
use nsh_core::prelude::*;
use std::sync::Arc;

pub fn muted(content: impl IntoReactive<SharedString>) -> Text {
    text(content)
        .text_xs()
        .text_color(move || theme().muted_foreground)
}

pub fn heading(content: &str) -> Text {
    text(content.to_owned())
        .text_sm()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(move || theme().card_foreground)
}

/// 悬停说明。
pub fn hint(content: &str) -> AnyElement {
    view()
        .px(px(8.))
        .py(px(5.))
        .max_w(px(280.))
        .rounded(px(6.))
        .border_1()
        .border_color(move || theme().border)
        .bg(move || theme().popover)
        .child(
            text(content.to_owned())
                .text_xs()
                .text_color(move || theme().popover_foreground),
        )
        .into_element()
}

pub fn rule() -> View {
    view().h(px(1.)).bg(move || theme().border)
}

/// 普通按钮。`on` 时以强调色显示。
pub fn action(
    label: impl IntoReactive<SharedString>,
    on: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .h(px(28.))
        .px(px(10.))
        .rounded(move || theme().radius)
        .role(AccessibilityRole::Button)
        .accessibility_state(move || AccessibilityState {
            selected: on(),
            ..Default::default()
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
        .child(text(label).text_sm().text_color(move || {
            if on() {
                theme().primary
            } else {
                theme().foreground
            }
        }))
}

/// 滚动区。正在输入时，点里面的按钮一次就生效。
pub fn scroller() -> Scroll {
    scroll().keyboard_taps(KeyboardTaps::Handled)
}

/// 主要按钮。`ready` 为假时变暗，不响应点击。
pub fn primary(
    label: impl Fn() -> String + 'static,
    ready: impl Fn() -> bool + Copy + 'static,
    press: impl Fn() + 'static,
) -> View {
    view()
        .flex_row()
        .items_center()
        .h(px(30.))
        .px(px(14.))
        .rounded(move || theme().radius)
        .role(AccessibilityRole::Button)
        .disabled(move || !ready())
        .disabled_style(|s| s.opacity(0.4))
        .bg(move || theme().primary)
        .hover(|s| s.opacity(0.92))
        .active(|s| s.opacity(0.75))
        .on_press(press)
        .child(
            text(label)
                .text_sm()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary_foreground),
        )
}

/// 单行文本框。
pub fn entry(label: &'static str, value: Signal<String>, placeholder: &'static str) -> Input {
    text_entry(label, placeholder)
        .value(value)
        .on_change(move |next: &str| value.set(next.to_owned()))
}

/// 由调用者提供文本值和写入方式。
pub fn text_entry(label: &'static str, placeholder: &'static str) -> Input {
    input()
        .placeholder(placeholder)
        .label(label)
        .text_sm()
        .h(px(30.))
        .px(px(10.))
        .rounded(move || theme().radius)
        .border_1()
        .border_color(move || theme().input)
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .placeholder_color(rgb(0x7f8a97))
}

/// 最多保留 `digits` 位小数，去掉末尾的零。
fn plain(value: Option<f64>, digits: usize) -> String {
    let Some(value) = value else {
        return String::new();
    };
    let text = format!("{value:.digits$}");
    let short = if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.')
    } else {
        &text
    };
    if short == "-0" { "0" } else { short }.to_owned()
}

/// 数字框，清空表示不指定。输入时保留原样，数值从别处改变时跟着更新，离开时还原无效的内容。
pub fn number(
    label: &'static str,
    placeholder: &'static str,
    digits: usize,
    value: impl Fn() -> Option<f64> + Copy + 'static,
    set: impl Fn(Option<f64>) + Copy + 'static,
) -> Input {
    let typed = signal(plain(untracked(value), digits));
    let read = |text: &str| text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
    effect(move || {
        let now = value();
        let same = untracked(|| typed.with(|t| plain(read(t), digits))) == plain(now, digits);
        if !same {
            typed.set(plain(now, digits));
        }
    });
    text_entry(label, placeholder)
        .value(typed)
        .on_change(move |next: &str| {
            typed.set(next.to_owned());
            match read(next) {
                Some(next) => set(Some(next)),
                None if next.trim().is_empty() => set(None),
                None => {}
            }
        })
        .on_blur(move || typed.set(plain(untracked(value), digits)))
}

/// 带标签的一行。
pub fn field(label: &str, control: impl IntoElement) -> View {
    view()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(muted(label.to_owned()).w(px(tr().common.label_width)))
        .child(view().flex_1().child(control))
}

/// 可以自由输入，也能从已有名称中选的文本框。同一组里只有 `active` 指向的一个展开候选。
pub fn suggest(
    label: &'static str,
    value: Signal<String>,
    placeholder: &'static str,
    names: impl Fn() -> Arc<Vec<String>> + Copy + 'static,
    active: Signal<Option<&'static str>>,
) -> View {
    const SHOWN: usize = 8;
    let matches = computed(move || {
        if active.get() != Some(label) {
            return vec![];
        }
        let query = value.with(|v| v.trim().to_lowercase());
        let names = names();
        let mut found = names.iter().filter(|n| n.to_lowercase().contains(&query));
        let list: Vec<_> = found.by_ref().take(SHOWN).cloned().collect();
        // 已经输入了完整名称
        if list.len() == 1 && list[0].to_lowercase() == query {
            return vec![];
        }
        list
    });
    view()
        .child(
            entry(label, value, placeholder)
                .on_focus(move || active.set(Some(label)))
                .on_change(move |next: &str| {
                    value.set(next.to_owned());
                    active.set(Some(label));
                }),
        )
        .child(when(
            move || matches.with(|m| !m.is_empty()),
            move || {
                view()
                    .mt(px(4.))
                    .rounded(move || theme().radius)
                    .border_1()
                    .border_color(move || theme().border)
                    .bg(move || theme().popover)
                    .child(each(
                        move || matches.get(),
                        Clone::clone,
                        move |name, _| {
                            view()
                                .px(px(10.))
                                .py(px(4.))
                                .role(AccessibilityRole::Button)
                                .hover(|s| s.bg(move || theme().accent))
                                .on_press(move || {
                                    value.set(untracked(|| name.get()));
                                    active.set(None);
                                })
                                .child(text(move || name.get()).text_sm().number_of_lines(1))
                        },
                    ))
            },
        ))
}

/// 一组互斥选项。
pub fn segments<T: Copy + PartialEq + 'static>(
    options: &[(T, &'static str)],
    value: impl Fn() -> T + Copy + 'static,
    pick: impl Fn(T) + Copy + 'static,
) -> View {
    let mut row = view()
        .flex_row()
        .gap(px(2.))
        .p(px(2.))
        .rounded(move || theme().radius)
        .bg(move || theme().muted);
    for &(option, label) in options {
        row = row.child(
            action(
                label.to_owned(),
                move || value() == option,
                move || pick(option),
            )
            .h(px(24.))
            .justify_center()
            .flex_1(),
        );
    }
    row
}

/// 下拉选择，选项多时可输入筛选。
pub fn choice(
    label: &'static str,
    items: impl Fn() -> Vec<SelectItem> + Copy + 'static,
    value: impl Fn() -> String + Copy + 'static,
    searchable: bool,
    pick: impl Fn(&str) + 'static,
) -> impl IntoElement {
    let title = move || {
        let chosen = value();
        items()
            .into_iter()
            .find(|i| *i.value == *chosen)
            .map_or_else(|| chosen.clone(), |i| i.title.to_string())
    };
    select()
        .items(items)
        .value(move || Some(SharedString::from(value())))
        .on_change(move |next: &Option<SharedString>| {
            if let Some(next) = next {
                pick(next);
            }
        })
        .accessibility_label(label)
        .searchable(searchable)
        .search_placeholder(tr().common.search)
        .offset(px(4.))
        .popup_style(|s| {
            s.p_1()
                .rounded_md()
                .border_1()
                .border_color(move || theme().border)
                .bg(move || theme().popover)
                .text_color(move || theme().popover_foreground)
                .shadow_md()
        })
        .item_class("rounded focus:bg-accent selected:text-primary")
        .trigger(
            view()
                .h(px(28.))
                .flex_row()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .px(px(9.))
                .rounded(move || theme().radius)
                .border_1()
                .border_color(move || theme().input)
                .bg(move || theme().background)
                .hover(|s| s.border_color(move || theme().muted_foreground))
                .child(text(title).text_sm().number_of_lines(1).flex_shrink(1.))
                .child(muted("▾".to_owned())),
        )
        .render_item(|item: &SelectEntry| {
            view()
                .px_2()
                .py_1()
                .child(text(item.title.clone()).text_sm().number_of_lines(1))
        })
}
