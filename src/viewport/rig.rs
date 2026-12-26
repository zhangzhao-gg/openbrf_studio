/*
 * [INPUT]: BRF 骨架、位置帧和四元数轨道、携带位
 * [OUTPUT]: Rig 的姿态、蒙皮矩阵与随身装备挂点
 * [POS]: 角色预览的骨骼求值
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Bone, Clip};
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};

/// 着色器调色板的骨骼上限。
pub(super) const BONES: usize = 64;

pub(super) struct Rig {
    bones: Vec<(String, i32, Vec3)>,
    order: Vec<usize>,
    rest: Vec<Mat4>,
    inverse: Vec<Mat4>,
    pub world: Vec<Mat4>,
}

// 相邻关键帧不一定等间隔。返回左右两帧和比例。
pub(super) fn bracket<T: Copy>(track: &[(i32, T)], time: f32) -> Option<(T, T, f32)> {
    let after = track.partition_point(|(t, _)| *t as f32 <= time);
    let (start, first) = *track.get(after.saturating_sub(1))?;
    if after == 0 || after == track.len() {
        return Some((first, first, 0.));
    }
    let (end, second) = track[after];
    Some((first, second, (time - start as f32) / (end - start) as f32))
}

fn local(bone: &Bone) -> Mat4 {
    let a = bone.axes;
    Mat4::from_cols(
        Vec3::new(a[0], a[1], a[2]).extend(0.),
        Vec3::new(a[3], a[4], a[5]).extend(0.),
        Vec3::new(a[6], a[7], a[8]).extend(0.),
        Vec3::from(bone.position).extend(1.),
    )
}

impl Rig {
    pub fn new(bones: &[Bone]) -> Result<Self> {
        ensure!(
            (1..=BONES).contains(&bones.len()),
            "预览支持 1 到 {BONES} 根骨骼"
        );
        let mut order = vec![];
        while order.len() < bones.len() {
            let before = order.len();
            for (i, bone) in bones.iter().enumerate() {
                if !order.contains(&i)
                    && (bone.parent < 0 || order.contains(&(bone.parent as usize)))
                {
                    order.push(i);
                }
            }
            ensure!(order.len() > before, "骨骼层级成环");
        }
        let rest: Vec<_> = bones.iter().map(local).collect();
        let mut rig = Self {
            bones: bones
                .iter()
                .map(|b| (b.name.to_ascii_lowercase(), b.parent, b.position.into()))
                .collect(),
            order,
            world: rest.clone(),
            inverse: vec![],
            rest,
        };
        rig.evaluate(None, 0.);
        rig.inverse = rig.world.iter().map(Mat4::inverse).collect();
        Ok(rig)
    }

    pub fn len(&self) -> usize {
        self.bones.len()
    }

    fn evaluate(&mut self, clip: Option<&Clip>, time: f32) {
        let shift = clip
            .and_then(|c| bracket(&c.translation, time))
            .map_or(Vec3::ZERO, |(a, b, t)| Vec3::from(a).lerp(Vec3::from(b), t));
        let root = Mat4::from_translation(shift);
        for &i in &self.order {
            let (_, parent, position) = self.bones[i];
            let turn = clip.and_then(|c| bracket(&c.rotations[i], time));
            let local = turn.map_or(self.rest[i], |(a, b, t)| {
                let (a, b) = (Quat::from_array(a), Quat::from_array(b));
                Mat4::from_rotation_translation(a.normalize().slerp(b.normalize(), t), position)
            });
            self.world[i] = match parent {
                ..0 => root,
                p => self.world[p as usize],
            } * local;
        }
    }

    pub fn pose(&mut self, clip: Option<&Clip>, time: f32) -> Result<()> {
        ensure!(
            clip.is_none_or(|c| c.rotations.len() == self.len()),
            "动作与当前骨架不匹配"
        );
        self.evaluate(clip, time);
        Ok(())
    }

    pub fn palette(&self) -> impl Iterator<Item = Mat4> {
        self.world.iter().zip(&self.inverse).map(|(w, i)| *w * *i)
    }

    pub fn bone(&self, name: &str) -> Option<usize> {
        self.bones
            .iter()
            .position(|(n, ..)| n.eq_ignore_ascii_case(name))
    }
}

enum Hang {
    /// 沿局部 Y 轴平移固定距离。
    Fixed(f32),
    /// 距离减去物品长度，让不同长度的武器对齐同一端。
    Tail(f32),
}
use Hang::{Fixed, Tail};

type Placement = (&'static str, [f32; 3], &'static [(char, f32)], Hang);

// 携带位为 itcf_carry_mask 的高 7 位。旋转按局部轴依次应用。
fn placement(carry: u8) -> Option<Placement> {
    const WAIST: &str = "abdomen";
    const BACK: &str = "thorax";
    Some(match carry {
        1 => (
            WAIST,
            [0.24, 0.1, 0.1],
            &[('y', 88.2), ('z', -126.05), ('x', 6.88), ('y', -11.46)],
            Fixed(0.),
        ),
        2 => (
            WAIST,
            [0.21, 0.12, 0.14],
            &[('y', 82.8), ('z', 57.3), ('y', 191.46)],
            Tail(0.3),
        ),
        3 => (
            WAIST,
            [0.04, 0.25, 0.15],
            &[('y', 9.), ('z', -143.24), ('y', -2.86)],
            Fixed(0.),
        ),
        4 => (
            WAIST,
            [-0.04, 0.25, 0.15],
            &[('y', -189.), ('z', -143.24), ('y', 2.86)],
            Fixed(0.),
        ),
        5 => (
            WAIST,
            [-0.21, 0.15, 0.],
            &[('y', 82.8), ('z', -143.24), ('y', -11.46)],
            Fixed(0.),
        ),
        6 => (
            WAIST,
            [-0.05, 0.03, -0.19],
            &[('y', 9.), ('z', 63.), ('y', 180.)],
            Fixed(0.),
        ),
        7 => (
            WAIST,
            [-0.23, 0.05, 0.],
            &[('y', 82.8), ('z', 28.65), ('y', -2.86), ('x', 11.46)],
            Fixed(0.),
        ),
        8 => (BACK, [-0.05, 0.02, -0.17], &[('z', 21.6)], Fixed(0.)),
        9 => (
            "thigh.R",
            [-0.1, 0., 0.05],
            &[('y', -90.), ('z', 54.), ('y', -5.73)],
            Fixed(0.),
        ),
        10 => (
            WAIST,
            [-0.07, 0.25, 0.15],
            &[('y', 9.), ('z', -85.94), ('y', -2.86)],
            Fixed(0.),
        ),
        11 => (
            WAIST,
            [0.25, 0.03, -0.1],
            &[('y', -252.), ('x', -14.32), ('z', -48.6)],
            Fixed(0.),
        ),
        12 => (
            WAIST,
            [0.21, 0.12, 0.14],
            &[('y', 82.8), ('z', 57.3), ('y', 191.46)],
            Tail(0.1),
        ),
        16 => (
            BACK,
            [-0.19, 0.29, -0.17],
            &[('z', 32.4), ('y', 180.)],
            Tail(0.3),
        ),
        17 => (BACK, [-0.19, 0.29, -0.17], &[('z', -147.6)], Fixed(0.)),
        18 => (
            BACK,
            [-0.19, 0.04, -0.18],
            &[('y', 189.), ('z', 63.)],
            Fixed(0.),
        ),
        19 => (
            BACK,
            [-0.22, -0.06, -0.2],
            &[('y', -179.82), ('z', 63.)],
            Fixed(0.),
        ),
        20 => (WAIST, [0.18, -0.1, -0.1], &[('y', 126.)], Fixed(0.)),
        21 => (
            BACK,
            [0.19, 0.34, -0.155],
            &[('z', -32.4), ('y', 81.), ('z', 5.73)],
            Tail(-0.5),
        ),
        22 => (
            BACK,
            [-0.05, 0., -0.19],
            &[('z', -32.4), ('y', -90.)],
            Fixed(0.),
        ),
        23 => (BACK, [-0.19, 0.29, -0.17], &[('z', 32.4)], Fixed(-0.67)),
        24 => (
            BACK,
            [-0.06, 0.18, -0.2],
            &[('y', -189.), ('z', 90.)],
            Fixed(0.),
        ),
        33 => (
            WAIST,
            [0.23, 0.15, 0.23],
            &[('y', -82.8), ('z', 85.94), ('y', -11.46)],
            Fixed(0.),
        ),
        34 => (
            WAIST,
            [0.05, 0.19, 0.24],
            &[('y', -126.), ('z', 103.13), ('y', -11.46)],
            Fixed(0.),
        ),
        _ => return None,
    })
}

/// 携带位对应的骨骼名与局部变换。
pub(super) fn carried(carry: u8, length: f32) -> Result<(&'static str, Mat4)> {
    let (bone, point, turns, hang) =
        placement(carry).with_context(|| format!("未知携带位置 {carry}"))?;
    let mut matrix = Mat4::from_translation(point.into());
    for &(axis, degrees) in turns {
        let angle = degrees.to_radians();
        matrix *= match axis {
            'x' => Mat4::from_rotation_x(angle),
            'y' => Mat4::from_rotation_y(angle),
            _ => Mat4::from_rotation_z(angle),
        };
    }
    let slide = match hang {
        Fixed(d) => d,
        Tail(offset) => offset - length,
    };
    Ok((bone, matrix * Mat4::from_translation(Vec3::Y * slide)))
}
