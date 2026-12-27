/*
 * [INPUT]: 摆好姿态的 Scene、骨骼与受击范围的显示设置、镜头
 * [OUTPUT]: 画在模型上面的线条，以及指针所指的骨骼和拖动的受击范围
 * [POS]: 骨骼和受击范围在视口中的显示与拾取
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Camera, Scene};
use crate::warband::Capsule;
use glam::{Mat4, Vec2, Vec3};

/// 骨骼和受击范围的显示设置。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Marks {
    /// 显示骨骼。
    pub bones: bool,
    /// 选中的骨骼，它带动的皮肤按权重着色。
    pub selected: Option<usize>,
    /// 按骨骼顺序排列的受击范围，空表示不显示。
    pub capsules: Vec<Option<Capsule>>,
}

/// 一根骨骼在当前姿态下的样子。
#[derive(Clone, PartialEq, Debug)]
pub struct Joint {
    pub name: String,
    pub parent: Option<usize>,
    /// 模型坐标，X 向右，Y 向前，Z 向上，单位米。
    pub position: Vec3,
}

/// 受击范围上可以拖动的点。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Grip {
    From,
    To,
    Radius,
}

/// 世界坐标中的一条线。起止点相同时是一个圆点。
pub(super) struct Stroke {
    pub from: Vec3,
    pub to: Vec3,
    pub color: [f32; 4],
    /// 以视口高度 800 时的像素计。
    pub width: f32,
}

const SHADE: [f32; 4] = [0.06, 0.08, 0.1, 0.75];
const BONE: [f32; 4] = [0.78, 0.86, 0.95, 1.];
const CHOSEN: [f32; 4] = [0.95, 0.74, 0.47, 1.];
const BODY: [f32; 4] = [0.35, 0.78, 0.72, 0.55];
/// 指针离骨骼多近算点中，以视口高度的比例计。
const REACH: f32 = 0.016;

/// 与轴垂直的两个方向，第一个尽量朝向镜头的侧面，半径的拖动点放在那里。
fn sides(axis: Vec3, sight: Vec3) -> (Vec3, Vec3) {
    let side = axis
        .cross(sight)
        .normalize_or(axis.any_orthonormal_vector());
    (side, axis.cross(side))
}

fn capsule(place: Mat4, c: &Capsule) -> (Vec3, Vec3, f32) {
    let at = |p: [f32; 3]| place.transform_point3(p.into());
    let scale = place.x_axis.truncate().length();
    (at(c.from), at(c.to), c.radius * scale)
}

fn outline(out: &mut Vec<Stroke>, ends: (Vec3, Vec3, f32), sight: Vec3, style: ([f32; 4], f32)) {
    const STEPS: usize = 24;
    let (from, to, radius) = ends;
    let (color, width) = style;
    let axis = (to - from).normalize_or(Vec3::Y);
    let (u, v) = sides(axis, sight);
    let mut line = |from, to| {
        out.push(Stroke {
            from,
            to,
            color,
            width,
        });
    };
    let turn = |i: usize| (i as f32 / STEPS as f32 * std::f32::consts::TAU).sin_cos();
    for i in 0..STEPS {
        let ((s0, c0), (s1, c1)) = (turn(i), turn(i + 1));
        for end in [from, to] {
            line(
                end + (u * c0 + v * s0) * radius,
                end + (u * c1 + v * s1) * radius,
            );
        }
        // 两端的半球，各画两条经线
        for side in [u, v] {
            let end = if s0 + s1 > 0. { to } else { from };
            line(
                end + (side * c0 + axis * s0) * radius,
                end + (side * c1 + axis * s1) * radius,
            );
        }
    }
    for side in [u, -u, v, -v] {
        line(from + side * radius, to + side * radius);
    }
}

/// 点到线段的距离。
fn distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let t = (p - a).dot(along) / along.length_squared().max(1e-12);
    p.distance(a + along * t.clamp(0., 1.))
}

impl Scene {
    /// 人物或所选骨架的全部骨骼，没有骨架时为空。
    pub fn joints(&self) -> Vec<Joint> {
        let Some((rig, scale)) = self.rig() else {
            return vec![];
        };
        let bones = rig.bones().zip(&rig.world);
        bones
            .map(|((name, parent), world)| Joint {
                name: name.to_owned(),
                parent,
                position: world.w_axis.truncate() * scale,
            })
            .collect()
    }

    /// 骨骼局部坐标到世界坐标。
    fn places(&self) -> Vec<Mat4> {
        let Some((rig, scale)) = self.rig() else {
            return vec![];
        };
        let base = self.orientation.matrix() * Mat4::from_scale(Vec3::splat(scale));
        rig.world.iter().map(|m| base * *m).collect()
    }

    /// 选中的受击范围的三个拖动点，世界坐标，顺序是两端和半径。
    pub fn grips(&self, camera: &Camera) -> Option<[(Grip, Vec3); 3]> {
        let sight = camera.sight();
        let bone = self.marks.selected?;
        let shape = self.marks.capsules.get(bone)?.as_ref()?;
        let (from, to, radius) = capsule(*self.places().get(bone)?, shape);
        let (side, _) = sides((to - from).normalize_or(Vec3::Y), sight);
        let edge = (from + to) / 2. + side * radius;
        Some([(Grip::From, from), (Grip::To, to), (Grip::Radius, edge)])
    }

    pub(super) fn strokes(&self, camera: &Camera) -> Vec<Stroke> {
        let places = self.places();
        let sight = camera.sight();
        let mut out = vec![];
        for (bone, place) in places.iter().enumerate() {
            let Some(Some(shape)) = self.marks.capsules.get(bone) else {
                continue;
            };
            let on = self.marks.selected == Some(bone);
            let style = if on { (CHOSEN, 1.6) } else { (BODY, 1.) };
            outline(&mut out, capsule(*place, shape), sight, style);
        }
        if self.marks.bones {
            let at: Vec<Vec3> = places.iter().map(|m| m.w_axis.truncate()).collect();
            let parents: Vec<_> = self.joints().iter().map(|j| j.parent).collect();
            let color = |bone| {
                if self.marks.selected == Some(bone) {
                    CHOSEN
                } else {
                    BONE
                }
            };
            // 先画一层深色的边，在浅色模型上也看得清
            for (color_of, grow) in [
                (&(|_| SHADE) as &dyn Fn(usize) -> [f32; 4], 2.),
                (&color, 0.),
            ] {
                for (bone, parent) in parents.iter().enumerate() {
                    let Some(parent) = *parent else { continue };
                    out.push(Stroke {
                        from: at[parent],
                        to: at[bone],
                        color: color_of(parent),
                        width: 2. + grow,
                    });
                }
                for (bone, &p) in at.iter().enumerate() {
                    let on = self.marks.selected == Some(bone);
                    out.push(Stroke {
                        from: p,
                        to: p,
                        color: color_of(bone),
                        width: if on { 10. } else { 6. } + grow,
                    });
                }
            }
        }
        for (_, p) in self.grips(camera).into_iter().flatten() {
            for (color, width) in [(SHADE, 13.), (CHOSEN, 10.), (SHADE, 5.)] {
                out.push(Stroke {
                    from: p,
                    to: p,
                    color,
                    width,
                });
            }
        }
        out
    }

    /// 视口中一点所指的骨骼。关节优先，其次是它到子骨骼的连线。坐标取 0 到 1。
    pub fn pick_bone(&self, camera: &Camera, x: f32, y: f32) -> Option<usize> {
        let wide = Vec2::new(camera.aspect, 1.);
        let pointer = Vec2::new(x, y) * wide;
        let places = self.places();
        let at: Vec<Option<Vec2>> = places
            .iter()
            .map(|m| Some(camera.project(m.w_axis.truncate())? * wide))
            .collect();
        let near = |found: &mut dyn Iterator<Item = (f32, usize)>| {
            let hits = found.filter(|(d, _)| *d < REACH);
            hits.min_by(|a, b| a.0.total_cmp(&b.0)).map(|hit| hit.1)
        };
        let joints = at.iter().enumerate();
        let mut joints = joints.filter_map(|(i, p)| Some((p.as_ref()?.distance(pointer), i)));
        near(&mut joints).or_else(|| {
            let bones = self.joints();
            let mut lines = bones.iter().enumerate().filter_map(|(i, bone)| {
                let parent = bone.parent?;
                Some((distance(pointer, at[parent]?, at[i]?), parent))
            });
            near(&mut lines)
        })
    }

    /// 视口中一点所指的拖动点。
    pub fn pick_grip(&self, camera: &Camera, x: f32, y: f32) -> Option<Grip> {
        let wide = Vec2::new(camera.aspect, 1.);
        let pointer = Vec2::new(x, y) * wide;
        let grips = self.grips(camera)?.into_iter();
        let near = grips.filter_map(|(grip, p)| {
            let away = (camera.project(p)? * wide).distance(pointer);
            (away < REACH).then_some((away, grip))
        });
        near.min_by(|a, b| a.0.total_cmp(&b.0)).map(|hit| hit.1)
    }

    /// 把选中的受击范围的一个点拖到指针处，离镜头的远近不变。
    pub fn drag_grip(&self, camera: &Camera, grip: Grip, x: f32, y: f32) -> Option<Capsule> {
        let bone = self.marks.selected?;
        let mut shape = *self.marks.capsules.get(bone)?.as_ref()?;
        let sight = camera.sight();
        let (_, start) = self.grips(camera)?.into_iter().find(|g| g.0 == grip)?;
        let (eye, ray) = camera.ray(x, y);
        let target = eye + ray * ((start - eye).dot(sight) / ray.dot(sight));
        let place = *self.places().get(bone)?;
        let local = place.inverse().transform_point3(target);
        match grip {
            Grip::From => shape.from = local.to_array(),
            Grip::To => shape.to = local.to_array(),
            Grip::Radius => {
                let (from, to) = (Vec3::from(shape.from), Vec3::from(shape.to));
                let axis = (to - from).normalize_or(Vec3::Y);
                let away = local - (from + to) / 2.;
                shape.radius = away.reject_from(axis).length().max(0.005);
            }
        }
        let numbers = shape.from.iter().chain(&shape.to).chain([&shape.radius]);
        numbers.into_iter().all(|v| v.is_finite()).then_some(shape)
    }
}
