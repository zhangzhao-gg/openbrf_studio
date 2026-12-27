/*
 * [INPUT]: 用户选择的 MOD 目录或启动参数
 * [OUTPUT]: 以预览为主的工作区，按需显示侧栏与播放控制
 * [POS]: 桌面应用的根组件
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 三维画面由 openbrf-studio 的渲染器直接绘制，界面使用各平台的原生控件。
mod agent;
mod browser;
mod checks;
mod commands;
mod dialogs;
mod editor;
mod export;
mod filter;
mod inspector;
mod kit;
mod mesh;
mod model;
mod motions;
mod selection;
mod stage;
mod transfer;
mod viewer;
mod widgets;
mod words;

use crate::viewport::Channel;
use commands::Command;
use dialogs::Dialog;
use filter::{Page, exists};
use model::Model;
use nsh_base::{SelectItem, SliderValue, Theme, slider, theme};
use nsh_core::{element::desktop::window as app_window, prelude::*};
use nsh_gpu::GpuViewExt;
#[cfg(target_os = "linux")]
use nsh_platform_linux as platform;
#[cfg(target_os = "macos")]
use nsh_platform_macos as platform;
#[cfg(target_os = "windows")]
use nsh_platform_windows as platform;
use serde_json::Value;
use stage::{Stage, Viewport};
use std::{
    path::PathBuf,
    process::{ExitCode, Termination},
    sync::{Mutex, PoisonError},
};
use widgets::{action, choice, hint, muted, primary, segments};
use words::{Language, tr};

/// 启动时打开的 MOD 与定位的记录，由命令行或测试在窗口出现前放入。
#[derive(Default)]
pub struct Start {
    pub module: Option<PathBuf>,
    pub game: Option<PathBuf>,
    /// `{"page":"troop","id":42}` 或 `{"page":"mesh","ids":[1,2]}`
    pub view: Option<Value>,
    /// 查询新版，在后台运行。
    pub update: Option<fn() -> anyhow::Result<Value>>,
}

static START: Mutex<Option<Start>> = Mutex::new(None);

/// 无界面测试与真实窗口使用同一个根组件。
pub fn root(start: Start) -> platform::Root {
    *START.lock().unwrap_or_else(PoisonError::into_inner) = Some(start);
    platform::Root::of::<App>()
}

/// 双击启动时系统会附带一个控制台窗口，此时程序是其中唯一的进程，将它关闭。
/// 从终端启动时保留，命令行输出照常可见。
#[cfg(windows)]
fn detach_console() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetConsoleProcessList(ids: *mut u32, count: u32) -> u32;
        fn FreeConsole() -> i32;
    }
    let mut ids = [0u32; 2];
    // SAFETY: 缓冲区长度与传入的数量一致，两个函数没有其他前提
    unsafe {
        if GetConsoleProcessList(ids.as_mut_ptr(), 2) == 1 {
            FreeConsole();
        }
    }
}

/// 把警告和错误写到标准错误，从终端启动时可以看到。
struct Warnings;

impl log::Log for Warnings {
    fn enabled(&self, about: &log::Metadata<'_>) -> bool {
        about.level() <= log::Level::Warn
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!("{} {}", record.target(), record.args());
        }
    }
    fn flush(&self) {}
}

/// 打开窗口，直到用户关闭。
pub fn launch(start: Start) -> anyhow::Result<()> {
    log::set_logger(&Warnings)?;
    log::set_max_level(log::LevelFilter::Warn);
    #[cfg(windows)]
    detach_console();
    let options = platform::AppOptions {
        title: "oh-my-openbrf".to_owned(),
        app_id: "studio.openbrf.desktop".to_owned(),
        size: (1280, 820),
        limits: platform::Limits::standalone(),
        appearance: platform::Appearance::Dark,
        ..Default::default()
    };
    let code = platform::run_app(platform::AppSource::Rust(root(start)), options);
    anyhow::ensure!(code.report() == ExitCode::SUCCESS, "窗口异常退出");
    Ok(())
}

/// 界面给出译名的动作，顺序与文字表的 `actions` 相同。
const ACTIONS: [&str; 26] = [
    "stand",
    "stand_unarmed",
    "stand_single",
    "stand_greatsword",
    "stand_staff",
    "stand_crossbow",
    "walk_forward",
    "run_forward",
    "ready_musket",
    "release_musket",
    "reload_musket",
    "ready_pistol",
    "release_pistol",
    "reload_pistol",
    "ready_bow",
    "release_bow",
    "ready_crossbow",
    "ready_slashright_twohanded",
    "release_slashright_twohanded",
    "ready_slashright_onehanded",
    "release_slashright_onehanded",
    "ride_0",
    "ride_1",
    "ride_2",
    "ride_3",
    "ride_4",
];

/// 常用动作的译名。
fn action_label(name: &str) -> Option<&'static str> {
    let at = ACTIONS.iter().position(|key| *key == name)?;
    Some(tr().app.actions[at])
}

/// 常用动作显示译名和原名，其余只有原名。
fn action_title(name: &str) -> String {
    action_label(name).map_or(name.to_owned(), |title| format!("{title}  {name}"))
}

/// 常用动作在前并使用译名，其余按动作表列出。
fn action_items(names: &[String]) -> Vec<SelectItem> {
    let common = ACTIONS
        .iter()
        .filter(|key| names.iter().any(|n| n == *key))
        .filter_map(|&key| Some(SelectItem::new(key, action_label(key)?)))
        .map(|item| item.group(tr().app.common_actions));
    let rest = names
        .iter()
        .filter(|n| !n.starts_with("unused") && !ACTIONS.contains(&n.as_str()))
        .map(|n| SelectItem::new(n.clone(), n.clone()).group(tr().app.all_actions));
    common
        .chain(std::iter::once(SelectItem::new("bind", tr().app.bind)))
        .chain(rest)
        .collect()
}

/// 平铺贴图的通道、缩放和序列播放。
fn picture_bar(model: Model) -> View {
    let exact = nsh_core::element::linked_signal(move || {
        model.selection.with(|s| s.current);
        false
    });
    let stage = stored(model.stage());
    let frames = move || {
        let id = model
            .selection
            .with(|s| s.current)
            .filter(|_| model.page.get() == Page::Texture);
        model.library.with(|l| {
            let image = l.as_ref()?.images.get(id?)?;
            Some(image.frames.len()).filter(|&n| n > 0)
        })
    };
    let zoom = move |on: bool| {
        exact.set(on);
        let edge = untracked(|| {
            model
                .flat
                .with(|f| f.shown.as_ref().map(|s| s.1.width.max(s.1.height)))
        });
        stage.get().update(|s| {
            s.reframe = Some(0.);
            s.exact = edge.filter(|_| on).map(|e| e as f32);
        });
    };
    // 上一帧显示出来后再读取下一帧
    effect(move || {
        let (playing, shown) = model.flat.with(|f| (f.playing, f.shown.is_some()));
        if !playing || !shown || model.loading.get() {
            return;
        }
        let Some(count) = untracked(frames) else {
            return;
        };
        let next = spawn(async move {
            timer(std::time::Duration::from_millis(90)).await;
            model.look(|f| f.frame = (f.frame + 1) % count);
        });
        cleanup(move || next.cancel());
    });
    view()
        .h(px(44.))
        .flex_row()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            segments(
                &[
                    (Channel::Rgba, "RGBA"),
                    (Channel::Rgb, "RGB"),
                    (Channel::Red, tr().app.red),
                    (Channel::Green, tr().app.green),
                    (Channel::Blue, tr().app.blue),
                    (Channel::Alpha, "Alpha"),
                ],
                move || model.flat.with(|f| f.channel),
                move |channel| model.look(|f| f.channel = channel),
            )
            .w(px(330.)),
        )
        .child(action(
            tr().app.fit.to_owned(),
            move || !exact.get(),
            move || zoom(false),
        ))
        .child(
            action("1∶1".to_owned(), move || exact.get(), move || zoom(true))
                .tooltip(hint(tr().app.exact)),
        )
        .child(when(
            move || frames().is_some(),
            move || {
                let last = move || frames().unwrap_or(1) - 1;
                view()
                    .flex_row()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        action(
                            move || {
                                if model.flat.with(|f| f.playing) {
                                    tr().common.pause
                                } else {
                                    tr().common.play
                                }
                                .to_owned()
                            },
                            move || model.flat.with(|f| f.playing),
                            move || model.look(|f| f.playing = !f.playing),
                        )
                        .label(tr().app.play_frames),
                    )
                    .child(
                        action(
                            "‹".to_owned(),
                            || false,
                            move || {
                                let last = untracked(last);
                                model.look(|f| {
                                    f.playing = false;
                                    f.frame = f.frame.checked_sub(1).unwrap_or(last);
                                });
                            },
                        )
                        .label(tr().app.previous),
                    )
                    .child(
                        action(
                            "›".to_owned(),
                            || false,
                            move || {
                                let last = untracked(last);
                                model.look(|f| {
                                    f.playing = false;
                                    f.frame = if f.frame < last { f.frame + 1 } else { 0 };
                                });
                            },
                        )
                        .label(tr().app.next),
                    )
                    .child(
                        muted(move || (tr().app.frame)(model.flat.with(|f| f.frame), last()))
                            .tabular_nums(),
                    )
            },
        ))
}

fn canvas_area(model: Model, timeline: Signal<bool>) -> View {
    let stage = model.stage();
    let area = signal((1f32, 1f32));
    // 按下时的位置，移动超过几个点才算拖动
    let start = signal(None::<(f32, f32)>);
    let last = signal(None::<(f32, f32)>);
    let (moved, wheel, pinch, picked) =
        (stage.clone(), stage.clone(), stage.clone(), stage.clone());
    let source = stage;
    let details = move || {
        model.flat.with(|f| {
            let Some((id, info)) = &f.shown else {
                return String::new();
            };
            let file = model
                .library
                .with(|l| l.as_ref()?.images.get(*id)?.file.clone());
            format!(
                "{}　·　{}　·　{} × {}　·　{}",
                file.unwrap_or_default(),
                info.format,
                info.width,
                info.height,
                (tr().app.levels)(info.levels)
            )
        })
    };
    let flat = move || matches!(model.page.get(), Page::Material | Page::Texture);
    view()
        .flex_1()
        .bg(rgb(0x29323e))
        .child(
            gpu_view()
                .renderer(move || Viewport::new(source.clone()))
                .absolute()
                .inset_0()
                .label(tr().app.viewport)
                .on_layout(move |b: &Bounds<Points>| {
                    area.set((b.size.width.0.max(1.), b.size.height.0.max(1.)));
                })
                .on_mouse_move(move |e: &MouseEvent| {
                    let at = (e.position.x.0, e.position.y.0);
                    let Some(button) = e.pressed_button else {
                        last.set(None);
                        return;
                    };
                    if let Some(from) = untracked(|| last.get()) {
                        let height = untracked(|| area.get()).1;
                        let (dx, dy) = ((at.0 - from.0) / height, (at.1 - from.1) / height);
                        let pan = button != MouseButton::Left || e.modifiers.shift;
                        moved.adjust(|camera| {
                            if pan {
                                camera.pan(dx, dy);
                            } else {
                                camera.orbit(dx, dy);
                            }
                        });
                    } else {
                        start.set(Some(at));
                    }
                    last.set(Some(at));
                })
                .on_wheel(move |e: &WheelEvent| {
                    let lines = match e.delta {
                        WheelDelta::Points(p) => p.y.0 / 60.,
                        WheelDelta::Lines(p) => p.y,
                    };
                    wheel.adjust(|camera| camera.zoom(0.9f32.powf(lines)));
                })
                .on_pinch(move |e: &PinchEvent| {
                    pinch.adjust(|camera| camera.zoom(1. / (1. + e.delta.0)));
                })
                .on_press(move |e: &PressEvent| {
                    dismiss_keyboard();
                    let at = (e.position.x.0, e.position.y.0);
                    let dragged = untracked(|| start.get())
                        .is_some_and(|s| (s.0 - at.0).hypot(s.1 - at.1) > 4.);
                    start.set(None);
                    if !dragged {
                        let (w, h) = untracked(|| area.get());
                        // 平铺的贴图不是网格
                        let known = |id: &usize| {
                            model.current().is_some_and(|c| exists(&c, Page::Mesh, *id))
                        };
                        let hit = picked.pick(at.0 / w, at.1 / h).filter(known);
                        model.picked.set(hit);
                        if let Some(id) =
                            hit.filter(|_| untracked(|| model.page.get()) == Page::Mesh)
                        {
                            model.focus(id);
                        }
                    }
                }),
        )
        .child(viewer::caption(model))
        .child(when(flat, move || {
            muted(details)
                .absolute()
                .top(px(54.))
                .left(px(20.))
                .right(px(20.))
                .number_of_lines(1)
                .pointer_events(PointerEvents::None)
        }))
        .child(when(
            move || !flat(),
            move || {
                view()
                    .absolute()
                    .bottom(px(20.))
                    .left(px(0.))
                    .right(px(0.))
                    .pointer_events(PointerEvents::BoxNone)
                    .items_center()
                    .child(viewer::dock(model, timeline))
            },
        ))
        .child(
            view()
                .absolute()
                .left(px(12.))
                .bottom(move || px(if flat() { 12. } else { 76. }))
                .right(px(12.))
                .gap(px(6.))
                .pointer_events(PointerEvents::BoxNone)
                .child(when(
                    // 网格页点中的部件直接显示在属性栏
                    move || model.picked.with(Option::is_some) && model.page.get() != Page::Mesh,
                    move || part_card(model),
                ))
                .child(
                    text(move || {
                        if model.loading.get() {
                            tr().app.loading.to_owned()
                        } else {
                            model.warnings.with(|w| w.join("\n"))
                        }
                    })
                    .text_xs()
                    .number_of_lines(4)
                    .text_color(move || theme().primary),
                ),
        )
}

/// 点中的部件，可跳到对应网格。
fn part_card(model: Model) -> View {
    let name = move || {
        model.library.with(|l| {
            let mesh = model.picked.get().and_then(|i| l.as_ref()?.meshes.get(i));
            mesh.map(|m| m.record.name.clone()).unwrap_or_default()
        })
    };
    view()
        .flex_row()
        .self_start()
        .rounded(move || theme().radius)
        .bg(move || theme().popover)
        .child(action(
            move || format!("{}　↗", name()),
            || false,
            move || {
                if let Some(id) = untracked(|| model.picked.get()) {
                    model.go(Page::Mesh, Some(id));
                }
            },
        ))
}

fn transport(model: Model) -> View {
    let stage = model.stage();
    let (seek, clock) = (stage.clone(), stage);
    // 播放时把渲染线程的进度显示到滑块
    effect(move || {
        if !model.playing.get() {
            return;
        }
        let clock = clock.clone();
        let ticker = spawn(async move {
            loop {
                timer(std::time::Duration::from_millis(50)).await;
                model.phase.set(clock.read(|s| s.phase));
            }
        });
        cleanup(move || ticker.cancel());
    });
    let play = move || model.play(!untracked(|| model.playing.get()));
    let steed = move || {
        model.library.with(|l| {
            l.as_ref()
                .and_then(|c| c.outfit(&model.outfit.get()).ok())
                .is_some_and(|o| o.worn.contains_key("horse"))
        })
    };
    view()
        .flex_row()
        .items_center()
        .gap(px(10.))
        .h(px(52.))
        .px(px(12.))
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(
            action(
                move || {
                    if model.playing.get() {
                        tr().common.pause
                    } else {
                        tr().common.play
                    }
                    .to_owned()
                },
                move || model.playing.get(),
                play,
            )
            .label(tr().app.toggle_play),
        )
        .child(view().w(px(170.)).child(choice(
            tr().app.action,
            move || model.playback.with(|p| action_items(&p.actions)),
            move || model.playback.with(|p| p.action.clone()),
            true,
            move |next| model.act(next.to_owned(), None),
        )))
        .child(when(
            move || model.playback.with(|p| p.variants.len() > 1),
            move || {
                choice(
                    tr().app.variants,
                    move || {
                        model.playback.with(|p| {
                            let rows = p.variants.iter().enumerate();
                            rows.map(|(i, fits)| {
                                SelectItem::new(i.to_string(), (tr().app.variant)(i + 1))
                                    .disabled(!fits)
                            })
                            .collect()
                        })
                    },
                    move || model.playback.with(|p| p.variant.to_string()),
                    false,
                    move |next| {
                        let action = untracked(|| model.playback.with(|p| p.action.clone()));
                        model.act(action, next.parse().ok());
                    },
                )
            },
        ))
        .child(
            slider()
                .value(move || SliderValue::from(f64::from(model.phase.get())))
                .min(0.)
                .max(1.)
                .step(0.001)
                .accessibility_label(tr().app.progress)
                .on_change(move |next: &SliderValue| {
                    let phase = next.end() as f32;
                    model.play(false);
                    model.phase.set(phase);
                    seek.update(|s| s.phase = phase);
                })
                .flex_1()
                .track_style(|s| s.h(px(4.)).rounded_full().bg(move || theme().accent))
                .range_style(|s| s.rounded_full().bg(move || theme().primary))
                .thumb_style(|s| s.size(px(14.)).rounded_full().bg(move || theme().primary)),
        )
        .child(
            muted(move || {
                let seconds = model.playback.with(|p| p.seconds);
                format!("{:.2} / {seconds:.2} s", model.phase.get() * seconds)
            })
            .tabular_nums()
            .w(px(90.)),
        )
        .child(when(steed, move || {
            action(
                tr().app.ride.to_owned(),
                move || model.mounted.get(),
                move || {
                    model.mounted.update(|v| *v = !*v);
                    model.show(false);
                },
            )
        }))
        .child(choice(
            tr().app.hand,
            || {
                [
                    ("auto", tr().app.hand_auto),
                    ("melee", tr().app.hand_melee),
                    ("ranged", tr().app.hand_ranged),
                    ("none", tr().app.hand_none),
                ]
                .map(|(v, t)| SelectItem::new(v, t))
                .into()
            },
            move || model.outfit.with(|s| s.hand.clone()),
            false,
            move |next| model.dress(|s| s.hand = next.to_owned()),
        ))
}

fn welcome(model: Model) -> View {
    let mut languages = view().flex_row().gap(px(4.));
    for language in Language::ALL {
        languages = languages.child(action(
            language.name(),
            move || model.language.get() == language,
            move || model.speak(language),
        ));
    }
    view()
        .flex_1()
        .items_center()
        .justify_center()
        .gap(px(14.))
        .child(
            text(tr().app.welcome)
                .text_2xl()
                .font_weight(FontWeight::BOLD),
        )
        .child(muted(tr().app.welcome_hint.to_owned()))
        .child(primary(
            || tr().app.open.to_owned(),
            move || !model.opening.get(),
            move || model.run(Command::Open),
        ))
        .child(languages)
}

fn workspace(model: Model) -> View {
    let timeline = signal(false);
    view()
        .flex_1()
        .flex_row()
        .child(when(
            move || !model.focus_mode.get(),
            move || browser::browser(model),
        ))
        .child(
            view()
                .flex_1()
                .child(canvas_area(model, timeline))
                .child(when(
                    move || matches!(model.page.get(), Page::Material | Page::Texture),
                    move || picture_bar(model),
                ))
                .child(when(
                    move || timeline.get() && model.playback.with(|p| p.actor),
                    move || transport(model),
                )),
        )
        .child(when(
            move || model.details.get() && !model.focus_mode.get(),
            move || inspector::inspector(model),
        ))
}

/// 有新版时说明版本和变化。安装由用户交给 Agent，这里只提醒一次。
fn announce(model: Model, check: fn() -> anyhow::Result<Value>) {
    model.task(async move {
        let info = match blocking(check).await.map_err(anyhow::Error::from).flatten() {
            Ok(info) => info,
            Err(e) => return log::info!("没有查到新版信息 {e:#}"),
        };
        if info["requires_approval"] != true {
            return;
        }
        let word = |key: &str| info[key].as_str().unwrap_or_default();
        let changes = info["changes"].as_array().into_iter().flatten();
        let changes: Vec<_> = changes.filter_map(Value::as_str).collect();
        let body =
            (tr().app.new_version_body)(word("current"), word("latest"), &changes.join("\n"));
        // 不打断正在填写或阅读的对话框
        while untracked(|| model.dialog.with(Option::is_some)) {
            timer(std::time::Duration::from_secs(1)).await;
        }
        model
            .dialog
            .set(Some(Dialog::notice(tr().app.new_version, body)));
    });
}

/// 主窗口。
#[component]
pub fn App() -> impl IntoElement {
    match Theme::from_json(include_str!("theme.json")) {
        Ok(theme) => set_tokens(theme),
        Err(e) => log::error!("主题无法读取 {e}"),
    }
    set_color_scheme(Appearance::Dark);
    let model = Model::new(Stage::default(), Language::remembered());
    commands::bind(model);
    effect(move || commands::menu_bar(model));
    let start = START.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(start) = start {
        if let Some(check) = start.update {
            announce(model, check);
        }
        if let Some(module) = start.module {
            model.open(module, start.game, start.view);
        }
    }
    let screen = move || {
        view()
            .flex_1()
            .child(viewer::header(model))
            .child(when(
                move || model.library.with(Option::is_some),
                move || workspace(model),
            ))
            .child(when(
                move || model.library.with(Option::is_none),
                move || welcome(model),
            ))
            .child(viewer::feedback(model))
            .child(dialogs::host(model))
    };
    // 换语言时重新建立全部界面，选择和填写的内容保存在 model 里
    let content = move || {
        view()
            .flex_1()
            .bg(move || theme().background)
            .text_color(move || theme().foreground)
            .child(dynamic(move || {
                model.language.get();
                screen()
            }))
    };
    app_window()
        .id("main")
        .title("oh-my-openbrf")
        .content(content)
}
