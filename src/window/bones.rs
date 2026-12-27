/*
 * [INPUT]: 视口里的骨架、当前姿势和它的受击范围
 * [OUTPUT]: 骨骼清单、选中骨骼的编号与位置、受击范围的修改
 * [POS]: 显示骨骼时的右栏，与视口共用选中的骨骼
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    creature,
    filter::Page,
    inspector::{fact, link, section},
    model::Model,
    transfer,
    widgets::{action, choice, field, hint, muted, number, primary},
    words::tr,
};
use crate::{
    transfer::{Import, Op, Request},
    viewport::{Joint, Marks},
    warband::Capsule,
};
use nsh_base::{SelectItem, theme};
use nsh_core::prelude::*;

/// 把选中的骨骼和受击范围交给视口。
pub fn bind(model: Model) {
    effect(move || {
        let marks = if model.rigged.get() {
            let shells = model.shells.get();
            Marks {
                bones: true,
                selected: model.bone.get(),
                capsules: model
                    .rig
                    .with(|r| if shells { r.capsules.clone() } else { vec![] }),
            }
        } else {
            Marks::default()
        };
        untracked(|| model.stage()).update(|s| s.marks = marks);
    });
}

/// 改动选中骨骼的受击范围。
pub fn reshape(model: Model, capsule: Option<Capsule>) {
    let Some(bone) = untracked(|| model.bone.get()) else {
        return;
    };
    model.rig.update(|r| {
        if let Some(slot) = r.capsules.get_mut(bone) {
            *slot = capsule;
        }
    });
}

/// 初次添加的受击范围：从这根骨骼到它的第一根子骨骼。
fn starting(joints: &[Joint], bone: usize) -> Capsule {
    let at = joints[bone].position;
    let child = joints.iter().find(|j| j.parent == Some(bone));
    let length = child.map_or(0.1, |c| c.position.distance(at)).max(0.02);
    Capsule {
        from: [0.; 3],
        to: [0., length, 0.],
        radius: length * 0.3,
    }
}

/// 核对改动。导入的模型连同它的说明文件一起更新，其他骨架只改受击范围文件。
fn propose(model: Model) {
    let Some(c) = model.current() else { return };
    let rig = untracked(|| model.rig.get());
    let Some(record) = rig.skeleton.map(|id| &c.skeletons[id].record) else {
        return;
    };
    let changes = rig.changes();
    let changes = changes.map(|i| (record.bones[i].name.clone(), rig.capsules[i]));
    let changes: std::collections::BTreeMap<_, _> = changes.collect();
    let mut known = c.creatures().iter();
    let own = known.find(|x| x.skeleton().eq_ignore_ascii_case(&record.name));
    if let Some(own) = own {
        return creature::revise(model, &own.name, move |settings| {
            settings.bodies.extend(changes);
        });
    }
    let request = Request {
        skeleton: Some(record.name.clone()),
        import: Some(Import {
            bodies: changes,
            ..Import::default()
        }),
        ..Request::new(Op::Bodies)
    };
    transfer::open(model, request, None);
}

/// 每根骨骼在层级里的深度，用来缩进。
fn depth(joints: &[Joint], bone: usize) -> usize {
    let above = |&b: &usize| joints.get(b)?.parent;
    std::iter::successors(Some(bone), above).skip(1).count()
}

pub fn view(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().bones;
    // 播放时位置随画面更新
    let joints = computed(move || {
        model.phase.get();
        model.rig.with(|r| r.skeleton);
        model.cut.with(|_| {});
        model.loading.get();
        untracked(|| model.stage()).joints()
    });
    let layout = computed(move || {
        joints.with(|j| {
            let bones = j.iter().enumerate();
            bones
                .map(|(i, b)| (b.name.clone(), depth(j, i)))
                .collect::<Vec<_>>()
        })
    });
    let reveal = element_ref();
    effect(move || {
        if let Some(bone) = model.bone.get() {
            reveal.scroll_to_index(bone as u32, percentage(0.4), px(0.), false);
        }
    });
    let item = move |at: usize| {
        let on = move || model.bone.get() == Some(at);
        let name = move || layout.with(|l| l.get(at).map(|b| b.0.clone()).unwrap_or_default());
        let inset = move || layout.with(|l| l.get(at).map_or(0, |b| b.1.min(10)));
        row()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .h(px(26.))
            .pr(px(8.))
            .rounded(px(5.))
            .role(AccessibilityRole::Button)
            .accessibility_state(move || AccessibilityState {
                selected: on(),
                ..Default::default()
            })
            .bg(move || theme().primary.opacity(if on() { 0.2 } else { 0. }))
            .hover(|s| s.bg(move || theme().secondary))
            .on_press(move || model.bone.set(Some(at)))
            .child(muted(at.to_string()).tabular_nums().text_right().w(px(24.)))
            .child(
                text(name)
                    .text_sm()
                    .number_of_lines(1)
                    .ml(move || px(inset() as f32 * 7.))
                    .text_color(move || {
                        if on() {
                            theme().primary
                        } else {
                            theme().foreground
                        }
                    }),
            )
    };
    let count = move || layout.with(Vec::len);
    let missing = computed(move || model.rig.with(|r| r.known.is_none()));
    row()
        .test_id("bones")
        .gap(px(8.))
        .child(skeleton(model))
        .child(when(move || count() == 0, move || muted(words.none)))
        .child(when(
            move || count() > 0,
            move || {
                row()
                    .gap(px(8.))
                    .child(
                        list(count, move |at| item(at.index()))
                            .element_ref(&reveal)
                            .estimated_item_size(px(26.))
                            .label(words.list)
                            .h(px(230.)),
                    )
                    .child(dynamic(move || {
                        let bone = model.bone.get().filter(|b| *b < count());
                        Some(match bone {
                            Some(bone) => details(model, joints, bone, missing.get()),
                            None => nsh_core::prelude::view().child(muted(words.choose)),
                        })
                    }))
                    .child(actions(model))
            },
        ))
}

/// 网格页可以换用别的骨架，兵种由皮肤决定。
fn skeleton(model: Model) -> View {
    let label = tr().common.skeleton;
    nsh_core::prelude::view().child(dynamic(move || {
        let c = model.library.get()?;
        let shown = model.rig.with(|r| r.skeleton)?;
        let name = c.skeletons.get(shown)?.record.name.clone();
        if model.page.get() != Page::Mesh {
            return Some(fact(label, name));
        }
        let names = c.skeletons.iter().enumerate();
        let names = names.map(|(i, s)| {
            let bones = (tr().bones.count)(s.record.bones.len());
            SelectItem::new(i.to_string(), format!("{}  {bones}", s.record.name))
        });
        let names = stored(names.collect::<Vec<_>>());
        Some(field(
            label,
            choice(
                label,
                move || names.get(),
                move || shown.to_string(),
                true,
                move |next| {
                    model.skeleton.set(next.parse().ok());
                    model.show(true);
                },
            ),
        ))
    }))
}

fn details(model: Model, joints: Memo<Vec<Joint>>, bone: usize, missing: bool) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().bones;
    let (name, parent) = untracked(|| {
        joints.with(|j| {
            let parent = j[bone].parent.map(|p| (p, j[p].name.clone()));
            (j[bone].name.clone(), parent)
        })
    });
    let mut above = row()
        .flex_row()
        .justify_between()
        .items_center()
        .child(muted(words.parent));
    above = match parent {
        Some((id, name)) => above.child(link(format!("{name}  #{id}"), move || {
            model.bone.set(Some(id));
        })),
        None => above.child(text(words.root).text_sm()),
    };
    let mut place = row().flex_row().gap(px(6.));
    for (axis, name) in ["X", "Y", "Z"].into_iter().enumerate() {
        let value = move || {
            let at = joints.with(|j| j.get(bone).map(|j| j.position[axis]));
            at.map_or(String::new(), |v| format!("{v:.3}"))
        };
        place = place.child(
            row()
                .flex_1()
                .flex_row()
                .items_center()
                .justify_between()
                .px(px(8.))
                .h(px(28.))
                .rounded(px(6.))
                .bg(move || theme().background)
                .child(muted(name))
                .child(text(value).text_xs().tabular_nums().selectable(true)),
        );
    }
    row()
        .gap(px(6.))
        .child(fact(tr().common.name, name))
        .child(fact(words.number, bone.to_string()))
        .child(above)
        .child(
            muted(words.position)
                .mt(px(4.))
                .tooltip(hint(words.position_hint)),
        )
        .child(place)
        .child(muted(words.weights))
        .child(body(model, joints, bone, missing))
}

/// 选中骨骼的受击范围。
fn body(model: Model, joints: Memo<Vec<Joint>>, bone: usize, missing: bool) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().bones;
    let part = section(words.body);
    if missing {
        return part.child(muted(words.missing));
    }
    let now = move || model.rig.with(|r| r.capsules.get(bone).copied().flatten());
    let there = computed(move || now().is_some());
    let axes = move |label: &'static str,
                     names: [&'static str; 3],
                     pick: fn(&mut Capsule) -> &mut [f32; 3]| {
        let mut line = row().flex_row().gap(px(4.));
        for (i, name) in names.into_iter().enumerate() {
            let value = move || now().map(|mut c| f64::from(pick(&mut c)[i]));
            let set = move |next: Option<f64>| {
                if let (Some(next), Some(mut c)) = (next, untracked(now)) {
                    pick(&mut c)[i] = next as f32;
                    reshape(model, Some(c));
                }
            };
            line = line.child(row().flex_1().child(number(name, "", 4, value, set)));
        }
        row().gap(px(3.)).child(muted(label)).child(line)
    };
    let radius = move |next: Option<f64>| {
        if let (Some(next), Some(mut c)) = (next.filter(|v| *v > 0.), untracked(now)) {
            c.radius = next as f32;
            reshape(model, Some(c));
        }
    };
    part.child(dynamic(move || {
        if !there.get() {
            return Some(
                row()
                    .flex_row()
                    .items_center()
                    .justify_between()
                    .child(muted(words.body_none))
                    .child(action(
                        words.body_add,
                        || false,
                        move || {
                            let shape = untracked(|| joints.with(|j| starting(j, bone)));
                            model.shells.set(true);
                            reshape(model, Some(shape));
                        },
                    )),
            );
        }
        Some(
            row()
                .gap(px(6.))
                .child(axes(words.from, words.axes_from, |c| &mut c.from))
                .child(axes(words.to, words.axes_to, |c| &mut c.to))
                .child(
                    row()
                        .flex_row()
                        .items_center()
                        .gap(px(8.))
                        .child(muted(words.radius))
                        .child(row().w(px(80.)).child(number(
                            words.radius,
                            "",
                            4,
                            move || now().map(|c| f64::from(c.radius)),
                            radius,
                        )))
                        .child(row().flex_1())
                        .child(action(
                            words.body_remove,
                            || false,
                            move || reshape(model, None),
                        )),
                )
                .child(muted(words.body_hint)),
        )
    }))
}

fn actions(model: Model) -> View {
    let row = nsh_core::prelude::view;
    let words = &tr().bones;
    let changed = move || model.rig.with(|r| r.changes().next().is_some());
    row()
        .gap(px(8.))
        .child(
            action(
                words.body_show,
                move || model.shells.get(),
                move || model.shells.update(|v| *v = !*v),
            )
            .self_start(),
        )
        .child(when(changed, move || {
            let base = untracked(|| model.rig.with(|r| r.known.as_ref().is_some_and(|k| !k.own)));
            let mut part = row().gap(px(8.));
            if base {
                part = part.child(muted(words.from_base));
            }
            part.child(
                row()
                    .flex_row()
                    .justify_end()
                    .gap(px(8.))
                    .child(action(
                        words.reset,
                        || false,
                        move || {
                            model.rig.update(|r| {
                                let count = r.capsules.len();
                                let known = r.known.as_ref();
                                r.capsules = known.map_or(vec![], |k| k.capsules.clone());
                                r.capsules.resize(count, None);
                            });
                        },
                    ))
                    .child(primary(
                        || tr().common.preview_changes.to_owned(),
                        || true,
                        move || propose(model),
                    )),
            )
        }))
}
