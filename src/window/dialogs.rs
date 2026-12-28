/*
 * [INPUT]: 需要用户阅读、填写或确认的内容
 * [OUTPUT]: 一次只显示一个的窗口内对话框
 * [POS]: 各功能对话框共用的外壳
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    agent::{self, Brief},
    checks,
    creature::{self, Draft},
    kit::{self, Kit},
    merge,
    model::Model,
    motions,
    transfer::{self, Form},
    widgets::{action, muted, rule, scroller},
    words::tr,
};
use nsh_base::{dialog, theme};
use nsh_core::prelude::*;

#[derive(Clone, PartialEq)]
pub enum Dialog {
    Notice(String, String),
    Form(Box<Form>),
    Creature(Draft),
    Pack(merge::Draft),
    Kit(Kit),
    Motions,
    Checks,
    Agent(Brief),
}

impl Dialog {
    pub fn notice(title: &str, body: impl Into<String>) -> Self {
        Self::Notice(title.to_owned(), body.into())
    }

    fn title(&self) -> String {
        match self {
            Self::Notice(title, _) => title.clone(),
            Self::Form(form) => form.title(),
            Self::Creature(_) => tr().creature.title.into(),
            Self::Pack(_) => tr().merge.title.into(),
            Self::Kit(kit) => (tr().kit.title)(&kit.name),
            Self::Motions => tr().motions.title.into(),
            Self::Checks => tr().command.check.into(),
            Self::Agent(_) => tr().agent.title.into(),
        }
    }
}

/// 当前对话框。`busy` 期间正在写入文件，不能关闭。
pub fn host(model: Model) -> impl IntoElement {
    dynamic(move || {
        model.dialog.get().map(|shown| {
            let busy = signal(false);
            let close = move || {
                if !untracked(|| busy.get()) {
                    model.dialog.set(None);
                }
            };
            let title = shown.title();
            let body = match shown {
                Dialog::Notice(_, body) => notice(&body),
                Dialog::Form(form) => transfer::form(model, &form, busy),
                Dialog::Creature(draft) => creature::view(model, &draft, busy),
                Dialog::Pack(draft) => merge::view(model, draft, busy),
                Dialog::Kit(kit) => kit::view(model, kit),
                Dialog::Motions => motions::view(model),
                Dialog::Checks => checks::view(model),
                Dialog::Agent(brief) => agent::view(model, brief),
            };
            dialog()
                .animation(ModalAnimation::Fade)
                .label(title.clone())
                .on_cancel(close)
                .flex_1()
                .child(
                    view()
                        .absolute()
                        .inset_0()
                        .bg(rgba(0x0000_0088))
                        .on_press(close),
                )
                .child(
                    view()
                        .test_id("dialog")
                        .m(auto())
                        .w(px(620.))
                        .max_h(relative(0.88))
                        .flex_shrink(1.)
                        .rounded(px(10.))
                        .border_1()
                        .border_color(move || theme().border)
                        .bg(move || theme().card)
                        .text_color(move || theme().foreground)
                        .shadow_lg()
                        .child(
                            view()
                                .h(px(46.))
                                .flex_row()
                                .items_center()
                                .justify_between()
                                .gap(px(10.))
                                .pl(px(18.))
                                .pr(px(10.))
                                .child(
                                    text(title)
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .number_of_lines(1)
                                        .flex_shrink(1.),
                                )
                                .child(action(tr().common.close.to_owned(), || false, close)),
                        )
                        .child(rule())
                        .child(body),
                )
        })
    })
}

fn notice(body: &str) -> View {
    view().flex_shrink(1.).child(
        scroller().flex_shrink(1.).child(
            view()
                .px(px(18.))
                .py(px(16.))
                .child(muted(body.to_owned()).selectable(true)),
        ),
    )
}
