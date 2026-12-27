/*
 * [INPUT]: 正在播放的动作、它在动作表里的一行和动画的帧范围
 * [OUTPUT]: 播放控制，动作区间、时长、过渡、声音点和事件的编辑
 * [POS]: 视口下方的时间轴，修改先在视口里试播，写入走资源操作表单
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    action_items, creature,
    dialogs::Dialog,
    filter::Page,
    model::{Library, Model},
    transfer,
    widgets::{action, choice, hint, muted, number, primary, text_entry},
    words::tr,
};
use crate::{
    Clip,
    transfer::{Act, Event, Import, Op, Request},
};
use nsh_base::{SelectItem, SliderValue, slider, theme};
use nsh_core::prelude::*;

/// 动作表里能修改的内容。
#[derive(Clone, PartialEq, Debug)]
pub struct Edit {
    pub start: i32,
    pub end: i32,
    pub seconds: f64,
    pub cyclic: bool,
    pub blend: Option<u8>,
    pub sounds: [Option<f64>; 2],
    pub events: Vec<Event>,
    /// 存成另一个动作时它的名称，空的表示改这个动作自己。
    pub fresh: String,
}

/// 一个动作变体，和还没有写入的修改。
#[derive(Clone, PartialEq, Debug)]
pub struct Cut {
    pub action: String,
    pub variant: usize,
    pub animation: String,
    /// 动画的第一帧和最后一帧。
    pub low: i32,
    pub high: i32,
    /// 同一段动画的其他动作有几个。
    pub shared: usize,
    /// 动作来自导入的模型时，它的名称。事件只有这种动作才有。
    pub creature: Option<String>,
    pub known: Edit,
    pub edit: Edit,
}

impl Cut {
    pub fn new(
        c: &Library,
        skeleton: Option<usize>,
        action: &str,
        variant: usize,
        clip: &Clip,
    ) -> Option<Self> {
        let all = &c.roster.actions;
        let row = all.iter().find(|a| a.name == action)?;
        let row = row.variants.get(variant)?;
        let frames = || clip.rotations.iter().flatten().map(|k| k.0);
        let uses = |a: &&crate::warband::Action| a.variants.iter().any(|v| v.clip == row.clip);
        let rig = skeleton.map(|id| c.skeletons[id].record.name.as_str());
        let creature = c.creatures().iter().find(|creature| {
            let own = rig.is_some_and(|r| r.eq_ignore_ascii_case(&creature.skeleton()));
            own && variant == 0 && creature.actions.iter().any(|a| a == action)
        });
        let saved = creature.and_then(|creature| {
            let list = creature.settings.actions.as_ref()?;
            let label = |a: &&Act| creature::full_name(&creature.name, &a.name) == action;
            list.iter().find(label)
        });
        let mut sounds = row.sounds();
        let known = Edit {
            start: row.start,
            end: row.end,
            seconds: f64::from(row.seconds),
            cyclic: row.cyclic(),
            blend: row.blend(),
            sounds: [sounds.next(), sounds.next()],
            events: saved.map_or(vec![], |a| a.events.clone()),
            fresh: String::new(),
        };
        Some(Self {
            action: action.to_owned(),
            variant,
            animation: row.animation.clone(),
            low: frames().min()?,
            high: frames().max()?,
            shared: all.iter().filter(uses).count().saturating_sub(1),
            creature: creature.map(|c| c.name.clone()),
            edit: known.clone(),
            known,
        })
    }

    /// 只写出改动过的项，其余沿用动作表原来的内容。
    fn act(&self, mut act: Act) -> Act {
        let (old, new) = (&self.known, &self.edit);
        (act.start, act.end) = (Some(new.start), Some(new.end));
        if (old.seconds - new.seconds).abs() > 1e-6 {
            act.seconds = Some(new.seconds);
        }
        if old.cyclic != new.cyclic {
            act.cyclic = Some(new.cyclic);
        }
        if old.blend != new.blend {
            act.blend = new.blend;
        }
        if old.sounds != new.sounds {
            act.sounds = Some(new.sounds.into_iter().flatten().collect());
        }
        act.events.clone_from(&new.events);
        act
    }

    /// 写出全部内容。重新导入时没有原来的一行可以沿用。
    fn whole(&self, act: Act) -> Act {
        let edit = &self.edit;
        // 走和跑没有指定时长时，步子跟着移动速度，只改事件和声音不应当变成固定时长
        let same = (self.known.start, self.known.end) == (edit.start, edit.end);
        let timed = !same || (self.known.seconds - edit.seconds).abs() > 1e-6;
        Act {
            seconds: act
                .seconds
                .or(Some(edit.seconds))
                .filter(|_| timed || act.seconds.is_some()),
            cyclic: Some(edit.cyclic),
            blend: edit.blend,
            sounds: Some(edit.sounds.into_iter().flatten().collect()),
            ..self.act(act)
        }
    }

    /// 用这段区间新建动作。是否循环由新动作的用途决定，除非改过。
    fn another(&self, base: Act) -> Act {
        let edit = &self.edit;
        Act {
            name: edit.fresh.clone(),
            seconds: Some(edit.seconds),
            cyclic: (self.known.cyclic != edit.cyclic).then_some(edit.cyclic),
            ..self.whole(base)
        }
    }

    /// 标尺显示的帧范围。原版的动画常有几万帧，只显示动作附近的一段。
    fn window(&self) -> (i32, i32) {
        let (a, b) = (self.known.start, self.known.end);
        let (first, last) = (a.min(b), a.max(b));
        let margin = (last - first).max(20);
        let (first, last) = (first - margin, last + margin);
        let (a, b) = (self.edit.start, self.edit.end);
        let first = first.max(self.low).min(a.min(b));
        let last = last.min(self.high).max(a.max(b));
        (first, last.max(first + 1))
    }

    /// 播放到 `phase` 时的帧号。
    fn frame(&self, phase: f32) -> i32 {
        let span = (self.edit.end - self.edit.start) as f32;
        self.edit.start + (span * phase).round() as i32
    }
}

/// 修改动作区间后，视口立刻按新的区间和时长播放。
pub fn bind(model: Model) {
    effect(move || {
        let Some(edit) = model.cut.with(|c| c.as_ref().map(|c| c.edit.clone())) else {
            return;
        };
        let seconds = edit.seconds as f32;
        untracked(|| model.stage()).update(|s| {
            let actor = s.actors.last_mut();
            if let Some(motion) = actor.and_then(|a| a.motions.0.as_mut()) {
                (motion.start, motion.end, motion.seconds) = (edit.start, edit.end, seconds);
            }
        });
        model.playback.update(|p| p.seconds = seconds);
    });
}

fn change(model: Model, edit: impl FnOnce(&mut Edit)) {
    model.cut.update(|c| {
        if let Some(c) = c {
            edit(&mut c.edit);
        }
    });
}

/// 核对改动。导入的模型连同它的说明文件一起更新，其他动作只改动作表。
fn propose(model: Model) {
    let Some(cut) = untracked(|| model.cut.get()) else {
        return;
    };
    let fresh = cut.edit.fresh.clone();
    let full = |fresh: &str| match &cut.creature {
        Some(creature) => creature::full_name(creature, fresh),
        None => fresh.to_owned(),
    };
    let known = |c: &Library| c.roster.actions.iter().any(|a| a.name == full(&fresh));
    if !fresh.is_empty() && model.current().is_some_and(|c| known(&c)) {
        let text = (tr().timeline.taken)(&full(&fresh));
        return model
            .dialog
            .set(Some(Dialog::notice(tr().timeline.fresh, text)));
    }
    let Some(name) = cut.creature.clone() else {
        let act = Act {
            name: cut.action.clone(),
            clip: cut.animation.clone(),
            variant: cut.variant,
            ..Act::default()
        };
        let request = Request {
            import: Some(Import {
                actions: Some(vec![if fresh.is_empty() {
                    cut.act(act)
                } else {
                    Act {
                        cyclic: Some(cut.edit.cyclic),
                        ..cut.another(act)
                    }
                }]),
                ..Import::default()
            }),
            ..Request::new(Op::Acts)
        };
        return transfer::open(model, request, None);
    };
    creature::revise(model, &name.clone(), move |settings| {
        let label = |a: &Act| creature::full_name(&name, &a.name) == cut.action;
        let Some(acts) = &mut settings.actions else {
            return;
        };
        let Some(at) = acts.iter().position(label) else {
            return;
        };
        if cut.edit.fresh.is_empty() {
            acts[at] = cut.whole(acts[at].clone());
        } else {
            let base = Act {
                name: String::new(),
                flags: 0,
                master: None,
                sequence: 0,
                ..acts[at].clone()
            };
            acts.push(cut.another(base));
        }
    });
}

pub fn view(model: Model) -> View {
    let editing = signal(false);
    nsh_core::prelude::view()
        .bg(move || theme().card)
        .border_t_1()
        .border_color(move || theme().border)
        .child(transport(model, editing))
        .child(when(
            move || editing.get() && model.cut.with(Option::is_some),
            move || editor(model),
        ))
}

fn transport(model: Model, editing: Signal<bool>) -> View {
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
    nsh_core::prelude::view()
        .flex_row()
        .items_center()
        .flex_wrap()
        .gap(px(10.))
        .min_h(px(52.))
        .py(px(8.))
        .px(px(12.))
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
        .child(nsh_core::prelude::view().w(px(170.)).child(choice(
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
                .min_w(px(150.))
                .track_style(|s| s.h(px(4.)).rounded_full().bg(move || theme().accent))
                .range_style(|s| s.rounded_full().bg(move || theme().primary))
                .thumb_style(|s| s.size(px(14.)).rounded_full().bg(move || theme().primary)),
        )
        .child(
            muted(move || {
                let (seconds, phase) = (model.playback.with(|p| p.seconds), model.phase.get());
                let frame = model.cut.with(|c| c.as_ref().map_or(0, |c| c.frame(phase)));
                (tr().timeline.now)(frame, phase * seconds, seconds)
            })
            .tabular_nums()
            .w(px(140.)),
        )
        .child(when(
            move || model.cut.with(Option::is_some),
            move || {
                action(
                    tr().timeline.edit,
                    move || editing.get(),
                    move || editing.update(|v| *v = !*v),
                )
                .tooltip(hint(tr().timeline.edit_hint))
            },
        ))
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
        .child(when(
            move || model.page.get() != Page::Mesh,
            move || {
                choice(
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
                )
            },
        ))
}

/// 一段连续的数字输入，左边是说明。
fn labelled(label: &'static str, width: f32, control: impl IntoElement) -> View {
    nsh_core::prelude::view()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(muted(label))
        .child(nsh_core::prelude::view().w(px(width)).child(control))
}

/// 时间轴上的一条竖线和它的名称，`at` 是在整段动画中的比例。
fn tick(at: f32, name: String, color: AdaptiveColor) -> View {
    nsh_core::prelude::view()
        .absolute()
        .top(px(0.))
        .bottom(px(0.))
        .left(relative(at.clamp(0., 1.)))
        .flex_row()
        .gap(px(3.))
        .pointer_events(PointerEvents::None)
        .child(nsh_core::prelude::view().w(px(1.)).bg(color))
        .child(text(name).text_xs().number_of_lines(1).text_color(color))
}

/// 动作附近的一段动画，两端的圆点是动作的起止帧，竖线是播放位置、声音点和事件。
fn ruler(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let look = move |read: fn(&Cut) -> f64| model.cut.with(|c| c.as_ref().map_or(0., read));
    let ticks = move || {
        let cut = model.cut.get()?;
        let (first, last) = cut.window();
        let place = |frame: f32| (frame - first as f32) / (last - first) as f32;
        let inside = |part: f64| {
            let (start, end) = (cut.edit.start as f32, cut.edit.end as f32);
            place(start + (end - start) * part as f32)
        };
        let mut line = row().absolute().inset_0();
        for event in &cut.edit.events {
            let at = place(event.frame as f32);
            line = line.child(tick(at, event.name.clone(), theme().primary));
        }
        for (name, sound) in tr().timeline.sounds.into_iter().zip(cut.edit.sounds) {
            if let Some(at) = sound {
                line = line.child(tick(inside(at), name.into(), theme().muted_foreground));
            }
        }
        Some(line)
    };
    let now = move || {
        let phase = model.phase.get();
        let cut = model.cut.get()?;
        let (first, last) = cut.window();
        let (start, end) = (cut.edit.start as f32, cut.edit.end as f32);
        let at = (start + (end - start) * phase - first as f32) / (last - first) as f32;
        Some(tick(at, String::new(), theme().foreground))
    };
    row()
        .h(px(40.))
        .child(
            row()
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .right(px(0.))
                .h(px(24.))
                .pointer_events(PointerEvents::None)
                .child(dynamic(ticks))
                .child(dynamic(now)),
        )
        .child(
            slider()
                .value(move || {
                    let (a, b) = (look(|c| c.edit.start.into()), look(|c| c.edit.end.into()));
                    SliderValue::from((a.min(b), a.max(b)))
                })
                .min(move || look(|c| c.window().0.into()))
                .max(move || look(|c| c.window().1.into()))
                .step(1.)
                .accessibility_label(tr().timeline.range)
                .on_change(move |next: &SliderValue| {
                    let (a, b) = (next.start() as i32, next.end() as i32);
                    // 倒放的动作起始帧在后
                    change(model, |e| {
                        (e.start, e.end) = if e.start > e.end { (b, a) } else { (a, b) };
                    });
                })
                .absolute()
                .bottom(px(0.))
                .left(px(0.))
                .right(px(0.))
                .h(px(16.))
                .track_style(|s| s.h(px(4.)).rounded_full().bg(move || theme().accent))
                .range_style(|s| s.rounded_full().bg(move || theme().primary))
                .thumb_style(|s| s.size(px(14.)).rounded_full().bg(move || theme().primary)),
        )
}

fn editor(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().timeline;
    let read = move |look: fn(&Edit) -> Option<f64>| {
        model.cut.with(|c| c.as_ref().and_then(|c| look(&c.edit)))
    };
    // 帧号留在动画之内
    let frame = move |next: Option<f64>, put: fn(&mut Edit, i32)| {
        let Some(next) = next else { return };
        model.cut.update(|c| {
            if let Some(c) = c {
                put(&mut c.edit, (next as i32).clamp(c.low, c.high));
            }
        });
    };
    let mut sounds = row().flex_row().items_center().gap(px(6.));
    for (i, label) in words.sounds.into_iter().enumerate() {
        let value = move || {
            model
                .cut
                .with(|c| c.as_ref().and_then(|c| c.edit.sounds[i]))
        };
        let set = move |next: Option<f64>| {
            change(model, |e| e.sounds[i] = next.map(|v| v.clamp(0., 1.)));
        };
        sounds = sounds.child(labelled(label, 56., number(label, "", 2, value, set)));
    }
    let changed = move || {
        model
            .cut
            .with(|c| c.as_ref().is_some_and(|c| c.known != c.edit))
    };
    row()
        .test_id("cut")
        .gap(px(10.))
        .px(px(14.))
        .pb(px(12.))
        .child(ruler(model))
        .child(
            row()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(labelled(
                    words.start,
                    58.,
                    number(
                        words.start,
                        "",
                        0,
                        move || read(|e| Some(e.start.into())),
                        move |v| frame(v, |e, v| e.start = v),
                    ),
                ))
                .child(labelled(
                    words.end,
                    58.,
                    number(
                        words.end,
                        "",
                        0,
                        move || read(|e| Some(e.end.into())),
                        move |v| frame(v, |e, v| e.end = v),
                    ),
                ))
                .child(labelled(
                    words.seconds,
                    64.,
                    number(
                        words.seconds,
                        "",
                        3,
                        move || read(|e| Some(e.seconds)),
                        move |v| {
                            if let Some(v) = v.filter(|v| *v > 0.) {
                                change(model, |e| e.seconds = v);
                            }
                        },
                    ),
                ))
                .child(
                    labelled(
                        words.blend,
                        50.,
                        number(
                            words.blend,
                            "",
                            0,
                            move || read(|e| e.blend.map(f64::from)),
                            move |v| {
                                let blend = v.map(|v| v.clamp(0., 254.) as u8);
                                change(model, |e| e.blend = blend);
                            },
                        ),
                    )
                    .tooltip(hint(words.blend_hint)),
                )
                .child(sounds.tooltip(hint(words.sound_hint)))
                .child(action(
                    words.cyclic,
                    move || {
                        model
                            .cut
                            .with(|c| c.as_ref().is_some_and(|c| c.edit.cyclic))
                    },
                    move || change(model, |e| e.cyclic = !e.cyclic),
                )),
        )
        .child(when(
            move || {
                model
                    .cut
                    .with(|c| c.as_ref().is_some_and(|c| c.creature.is_some()))
            },
            move || events(model),
        ))
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(muted(words.fresh))
                .child(
                    row().w(px(180.)).child(
                        text_entry(words.fresh, words.fresh_empty)
                            .value(move || {
                                model.cut.with(|c| {
                                    c.as_ref().map_or(String::new(), |c| c.edit.fresh.clone())
                                })
                            })
                            .on_change(move |next: &str| {
                                let plain = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                                let name: String = next.chars().filter(plain).collect();
                                change(model, |e| e.fresh = name.to_ascii_lowercase());
                            }),
                    ),
                )
                .tooltip(hint(words.fresh_hint)),
        )
        .child(
            row()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    muted(move || {
                        let about = model.cut.with(|c| {
                            let c = c.as_ref()?;
                            let whole = (words.whole)(&c.animation, c.low, c.high);
                            Some(match c.shared {
                                0 => whole,
                                n => format!("{whole}　·　{}", (words.shared)(n)),
                            })
                        });
                        about.unwrap_or_default()
                    })
                    .number_of_lines(1)
                    .flex_1(),
                )
                .child(when(changed, move || {
                    action(
                        tr().bones.reset,
                        || false,
                        move || {
                            model.cut.update(|c| {
                                if let Some(c) = c {
                                    c.edit = c.known.clone();
                                }
                            });
                        },
                    )
                }))
                .child(primary(
                    || tr().common.preview_changes.to_owned(),
                    changed,
                    move || propose(model),
                )),
        )
}

/// 导入的模型可以给动作加上有名称的时刻。
fn events(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().timeline;
    let name = signal(String::new());
    let frame = move || {
        let phase = model.phase.get();
        model.cut.with(|c| c.as_ref().map_or(0, |c| c.frame(phase)))
    };
    let list = move || {
        model
            .cut
            .with(|c| c.as_ref().map_or(vec![], |c| c.edit.events.clone()))
    };
    row()
        .flex_row()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .child(muted(words.events).tooltip(hint(words.events_hint)))
        .child(each(
            move || list().into_iter().enumerate().collect::<Vec<_>>(),
            |(i, e)| (*i, e.name.clone(), e.frame),
            move |event, _| {
                let (at, event) = untracked(|| event.get());
                row()
                    .flex_row()
                    .items_center()
                    .pl(px(10.))
                    .rounded(px(6.))
                    .bg(move || theme().secondary)
                    .child(text((words.event)(&event.name, event.frame)).text_xs())
                    .child(
                        action(
                            "×",
                            || false,
                            move || {
                                change(model, |e| {
                                    if at < e.events.len() {
                                        e.events.remove(at);
                                    }
                                });
                            },
                        )
                        .label((words.remove_event)(&event.name)),
                    )
            },
        ))
        .child(
            row().w(px(120.)).child(
                text_entry(words.event_name, words.event_name)
                    .value(name)
                    .on_change(move |next: &str| {
                        // 脚本里只能用英文、数字和下划线
                        let plain = |c: &char| c.is_ascii_alphanumeric() || *c == '_';
                        name.set(next.chars().filter(plain).collect());
                    }),
            ),
        )
        .child(action(
            move || (words.add_event)(frame()),
            || false,
            move || {
                let event = Event {
                    name: untracked(|| name.get()),
                    frame: untracked(frame),
                };
                if !event.name.is_empty() {
                    change(model, |e| {
                        e.events.push(event);
                        e.events.sort_by_key(|e| e.frame);
                    });
                    name.set(String::new());
                }
            },
        ))
}
