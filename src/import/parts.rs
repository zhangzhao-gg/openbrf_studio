/*
 * [INPUT]: 任意来源的 Scene 与导入选项
 * [OUTPUT]: 每根骨骼一个硬零件，附带逐帧的位置、朝向和缩放
 * [POS]: 机械用的换算。零件在游戏里是独立的场景物件，不受骨骼数量和只能旋转的限制
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    Options, Paint, Scene,
    model::{Skinned, bind, frame, hierarchy, label, skinned},
};
use crate::smd::Corner;
use anyhow::{Result, ensure};
use glam::{DMat4, DQuat, DVec3};
use std::collections::BTreeSet;

#[derive(Clone, Copy)]
pub(crate) struct Place {
    pub at: DVec3,
    pub turn: DQuat,
    pub size: DVec3,
}

pub(crate) struct Block {
    pub name: String,
    /// 材质编号和三角面，坐标相对零件自己的原点。
    pub faces: Vec<(usize, Vec<[Corner; 3]>)>,
    pub rest: Place,
}

pub(crate) struct Course {
    pub name: String,
    pub seconds: f64,
    pub looped: bool,
    /// 每帧各零件的位置。
    pub frames: Vec<Vec<Place>>,
}

pub(crate) struct Machine {
    pub blocks: Vec<Block>,
    pub courses: Vec<Course>,
    pub size: [f64; 3],
}

fn place(matrix: &DMat4, scale: f64) -> Place {
    let f = frame(matrix);
    let long = |v: glam::DVec4| v.truncate().length();
    Place {
        at: f.at * scale,
        turn: f.turn,
        size: DVec3::new(
            long(matrix.x_axis),
            long(matrix.y_axis),
            long(matrix.z_axis),
        ),
    }
}

impl Machine {
    /// 返回机械和材质。
    pub fn split(mut scene: Scene, opt: &Options) -> Result<(Self, Vec<Paint>)> {
        opt.choose(&mut scene)?;
        let basis = opt.basis(&scene);
        let world: Vec<_> = scene.rest().iter().map(|m| basis * *m).collect();
        let joints = hierarchy(&scene)?;
        let rest = bind(&scene, &joints, &world);
        let parts: Vec<Skinned> = scene
            .parts
            .iter()
            .map(|p| skinned(&scene, p, &joints, &rest, &world))
            .collect();
        let points = || parts.iter().flat_map(|p| &p.points);
        ensure!(points().all(|p| p.is_finite()), "模型含有无效坐标");
        let low = points().copied().reduce(DVec3::min).unwrap_or_default();
        let high = points().copied().reduce(DVec3::max).unwrap_or_default();
        let scale = opt.factor((high - low).z)?;

        // 三角面整个归带动它最多的骨骼
        let mut faces: Vec<Vec<(usize, Vec<[Corner; 3]>)>> = vec![vec![]; joints.nodes.len()];
        let frames: Vec<_> = rest.iter().map(frame).collect();
        for part in &parts {
            for face in &part.faces {
                let mut pull: Vec<(usize, f64)> = vec![];
                for (bone, weight) in face.iter().flat_map(|&i| &part.links[i as usize]) {
                    match pull.iter_mut().find(|p| p.0 == *bone) {
                        Some(p) => p.1 += weight,
                        None => pull.push((*bone, *weight)),
                    }
                }
                let most = pull.iter().max_by(|a, b| a.1.total_cmp(&b.1));
                let bone = most.map_or(0, |p| p.0);
                let undo = frames[bone].turn.inverse();
                let corners = face.map(|i| {
                    let i = i as usize;
                    let position = undo * (part.points[i] - frames[bone].at) * scale;
                    Corner {
                        position: position.as_vec3().to_array(),
                        normal: (undo * part.normals[i]).as_vec3().to_array(),
                        uv: part.uv[i],
                        weights: vec![],
                    }
                });
                let list = &mut faces[bone];
                match list.iter_mut().find(|l| l.0 == part.paint) {
                    Some(l) => l.1.push(corners),
                    None => list.push((part.paint, vec![corners])),
                }
            }
        }
        let used: Vec<usize> = (0..faces.len()).filter(|&b| !faces[b].is_empty()).collect();
        ensure!(!used.is_empty(), "文件里没有三角面");
        let mut names = BTreeSet::new();
        let blocks = used
            .iter()
            .map(|&b| {
                let name = joints.nodes[b].map_or("base", |n| scene.nodes[n].name.as_str());
                Block {
                    name: label(name, &mut names),
                    faces: std::mem::take(&mut faces[b]),
                    rest: Place {
                        at: frames[b].at * scale,
                        turn: frames[b].turn,
                        size: DVec3::ONE,
                    },
                }
            })
            .collect();

        // 零件的网格已经摆成初始姿势，动画里只需要相对初始姿势的变换
        let start: Vec<DMat4> = used
            .iter()
            .map(|&b| DMat4::from_rotation_translation(frames[b].turn, frames[b].at))
            .collect();
        let undo: Vec<DMat4> = used.iter().map(|&b| rest[b].inverse()).collect();
        let mut courses = vec![];
        for take in &scene.takes {
            let mut poses: Vec<Vec<Place>> = vec![];
            for pose in &take.poses {
                let world = scene.world(pose);
                let mut now = vec![];
                for (i, &b) in used.iter().enumerate() {
                    let joint = joints.nodes[b].map_or(rest[b], |n| basis * world[n]);
                    let mut at = place(&(joint * undo[i] * start[i]), scale);
                    // 朝向逐帧取较近的四元数
                    if let Some(before) = poses.last().map(|p| p[i].turn)
                        && before.dot(at.turn) < 0.
                    {
                        at.turn = -at.turn;
                    }
                    now.push(at);
                }
                poses.push(now);
            }
            ensure!(
                poses
                    .iter()
                    .flatten()
                    .all(|p| p.at.is_finite() && p.turn.is_finite()),
                "动画含有无效数值"
            );
            let ends = poses.first().zip(poses.last());
            let looped = poses.len() > 2
                && ends.is_some_and(|(a, b)| {
                    let mut both = a.iter().zip(b);
                    both.all(|(a, b)| {
                        a.at.distance(b.at) < 0.02 && a.turn.dot(b.turn).abs() > 0.9995
                    })
                });
            courses.push(Course {
                name: take.name.clone(),
                seconds: take.seconds,
                looped,
                frames: poses,
            });
        }
        let machine = Self {
            blocks,
            courses,
            size: ((high - low) * scale).to_array(),
        };
        Ok((machine, scene.paints))
    }
}
