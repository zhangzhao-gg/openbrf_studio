/*
 * [INPUT]: 任意来源的 Scene 与导入选项
 * [OUTPUT]: BRF 约定的骨架、按材质分开的蒙皮网格、逐帧旋转，以及与原动画相比的误差
 * [POS]: 外来模型的换算层。BRF 的骨骼只保存旋转，位移只有根骨骼一条，这里算出由此丢掉多少
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{BONES, PALETTE, Paint, Part, Scene, Take, WIDE};
use crate::{Bone, smd::Corner};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat3, DMat4, DQuat, DVec3, Mat3};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    /// 大小倍率。与 height 同时省略时保持原大小。
    pub scale: Option<f64>,
    /// 初始姿势的高度，单位米，优先于 scale。
    pub height: Option<f64>,
    /// 绕竖直轴转多少度，用来让模型面朝 Y 轴。
    pub turn: f64,
    pub fps: f64,
    /// 去掉走跑动作里的水平前进，由游戏移动人物。
    pub in_place: bool,
    /// 骨骼超过上限时，把影响最小的末端骨骼并入父骨骼。
    pub reduce: bool,
    /// 骨骼上限，32 到 255。超过 64 时游戏要装有插件加载器的 limits 插件。
    pub max_bones: usize,
    /// 只导入这些动画，空表示全部。
    pub clips: Vec<String>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            scale: None,
            height: None,
            turn: 0.,
            fps: 30.,
            in_place: false,
            reduce: false,
            max_bones: BONES,
            clips: vec![],
        }
    }
}

impl Options {
    /// 只留下选中的动画。
    pub(super) fn choose(&self, scene: &mut Scene) -> Result<()> {
        let known: Vec<_> = scene.takes.iter().map(|t| t.name.clone()).collect();
        for name in &self.clips {
            ensure!(
                known.contains(name),
                "没有动画 {name}，文件里有 {}",
                known.join("、")
            );
        }
        if !self.clips.is_empty() {
            scene.takes.retain(|t| self.clips.contains(&t.name));
        }
        Ok(())
    }

    pub(super) fn basis(&self, scene: &Scene) -> DMat4 {
        DMat4::from_rotation_z(self.turn.to_radians()) * scene.basis
    }

    /// 由原来的高度算出倍率。
    pub(super) fn factor(&self, height: f64) -> Result<f64> {
        let scale = match (self.height, self.scale) {
            (Some(wanted), _) => {
                ensure!(height > 0., "模型没有高度，请改用 scale");
                wanted / height
            }
            (None, scale) => scale.unwrap_or(1.),
        };
        ensure!(scale.is_finite() && scale > 0., "大小倍率必须大于 0");
        Ok(scale)
    }
}

/// 一段动画的长度和换算误差。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Track {
    pub name: String,
    pub frames: usize,
    pub seconds: f64,
    /// 首尾姿势相同，适合循环播放。
    pub looped: bool,
    /// 根骨骼从第一帧到最后一帧的水平移动，单位米。
    pub travel: f64,
    /// 换算后皮肤偏离原动画的距离，单位厘米。含丢掉的位移、缩放、权重和并入的骨骼。
    pub error_cm: f64,
    /// 95% 的皮肤偏离不超过这个距离。
    pub usual_cm: f64,
    /// 偏离最大的皮肤主要受哪根骨骼带动。
    pub error_bone: String,
    /// 骨骼单独缩放的最大比例，1 表示没有缩放。
    pub stretch: f64,
    pub stretch_bone: String,
    #[serde(skip)]
    stretch_id: usize,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Report {
    pub bones: usize,
    pub source_bones: usize,
    /// 因超过上限并入父骨骼的骨骼。
    pub merged: Vec<String>,
    /// 去掉的控制骨骼，只用来在三维软件里摆姿势，不带动皮肤。
    pub helpers: Vec<String>,
    /// 换了父骨骼的骨骼和新的父骨骼。原来的父骨骼要靠位移带动它，新的只靠旋转就够。
    pub moved: Vec<(String, String)>,
    /// 不带动任何皮肤的骨骼，可以用来挂武器。
    pub idle: Vec<String>,
    pub triangles: usize,
    /// 受 4 根以上骨骼影响、只保留最大 4 个权重的顶点。
    pub crowded: usize,
    /// 这些顶点最多丢掉的权重。
    pub dropped_weight: f64,
    /// 初始姿势的宽、长、高，单位米。
    pub size: [f64; 3],
    pub scale: f64,
    pub shapes: Vec<String>,
    pub clips: Vec<Track>,
    /// 登记成种族或坐骑时，头和双手用了哪根骨骼。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grips: Option<super::Found>,
}

/// 每帧根骨骼相对初始位置的位移，和各骨骼相对父骨骼的旋转。
pub(crate) struct Motion {
    pub name: String,
    pub seconds: f64,
    pub looped: bool,
    pub frames: Vec<(DVec3, Vec<DQuat>)>,
}

pub(crate) struct Piece {
    pub paint: usize,
    pub triangles: Vec<[Corner; 3]>,
    /// 每种形变下各三角面角的位置和法线，顺序与 triangles 展开后相同。
    pub shapes: Vec<Vec<([f32; 3], [f32; 3])>>,
}

pub(crate) struct Model {
    pub bones: Vec<Bone>,
    pub pieces: Vec<Piece>,
    pub paints: Vec<Paint>,
    pub motions: Vec<Motion>,
    pub report: Report,
}

/// 去掉缩放和切变后的朝向、位置与体积缩放。镜像的骨骼翻转局部 X 轴，初始姿势和动画用同一规则。
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub turn: DQuat,
    pub at: DVec3,
    size: f64,
}

pub(super) fn frame(m: &DMat4) -> Frame {
    let linear = DMat3::from_mat4(*m);
    let volume = linear.determinant();
    let y = linear.y_axis.normalize_or(DVec3::Y);
    let z = (linear.z_axis - y * linear.z_axis.dot(y)).normalize_or(y.any_orthonormal_vector());
    Frame {
        turn: DQuat::from_mat3(&DMat3::from_cols(y.cross(z), y, z)).normalize(),
        at: m.w_axis.truncate(),
        size: volume.abs().cbrt(),
    }
}

pub(super) struct Joints {
    /// 节点编号，父关节在前。None 是补上的静止根。
    pub nodes: Vec<Option<usize>>,
    parents: Vec<Option<usize>>,
    /// 节点编号到关节编号，没有关节的节点归最近的祖先。
    owner: Vec<Option<usize>>,
}

/// 蒙皮用到的节点，加上自己会动并带着网格的节点。
fn moving(scene: &Scene) -> BTreeSet<usize> {
    let mut joints: BTreeSet<usize> = scene
        .skins
        .iter()
        .flat_map(|s| s.joints.iter().map(|j| j.0))
        .collect();
    let animated: Vec<bool> = (0..scene.nodes.len())
        .map(|n| {
            let mut poses = scene.takes.iter().flat_map(|t| &t.poses);
            poses.any(|p| !p[n].abs_diff_eq(scene.nodes[n].local, 1e-6))
        })
        .collect();
    for part in scene.parts.iter().filter(|p| p.skin.is_none()) {
        let mut at = Some(part.node);
        while let Some(n) = at {
            if joints.contains(&n) {
                break;
            }
            if animated[n] {
                joints.insert(n);
            }
            at = scene.nodes[n].parent;
        }
    }
    joints
}

pub(super) fn hierarchy(scene: &Scene) -> Result<Joints> {
    let chosen = moving(scene);
    ensure!(
        !chosen.is_empty() || scene.morphs.is_empty(),
        "文件里的动画 {} 只改变形变，没有骨架，也没有会动的零件。游戏里的动作靠骨骼带动，请在 Blender 里给模型绑上骨架再导出",
        scene.morphs.join("、")
    );
    ensure!(
        !chosen.is_empty(),
        "文件里没有骨架，也没有会动的零件。静态模型请用 OBJ 导入"
    );
    let above = |n: usize| {
        let mut at = scene.nodes[n].parent;
        while let Some(p) = at
            && !chosen.contains(&p)
        {
            at = scene.nodes[p].parent;
        }
        at
    };
    let parents: Vec<(usize, Option<usize>)> = chosen.iter().map(|&n| (n, above(n))).collect();
    let roots: Vec<usize> = parents
        .iter()
        .filter(|p| p.1.is_none())
        .map(|p| p.0)
        .collect();
    let mut out = Joints {
        nodes: vec![],
        parents: vec![],
        owner: vec![None; scene.nodes.len()],
    };
    let held = |n: usize| std::iter::successors(Some(n), |&n| scene.nodes[n].parent);
    let mut loose = scene.parts.iter().filter(|p| p.skin.is_none());
    // 有不动的零件时补一个静止的根，否则车身会跟着某个车轮转
    let still = loose.any(|p| !held(p.node).any(|n| chosen.contains(&n)));
    let mut stack: Vec<(usize, Option<usize>)> = vec![];
    if still {
        out.nodes.push(None);
        out.parents.push(None);
        stack.extend(roots.iter().rev().map(|&n| (n, Some(0))));
    } else {
        // 最大的一棵作为根，辅助用的其余几棵挂在它下面
        let size = |root: usize| {
            chosen
                .iter()
                .filter(|&&n| held(n).any(|p| p == root))
                .count()
        };
        let main = roots.iter().copied().rev().max_by_key(|&r| size(r));
        let main = main.context("骨架没有根骨骼")?;
        stack.extend(
            roots
                .iter()
                .rev()
                .filter(|&&n| n != main)
                .map(|&n| (n, Some(0))),
        );
        stack.push((main, None));
    }
    // 深度优先，父骨骼的编号总小于子骨骼
    while let Some((node, parent)) = stack.pop() {
        let id = out.nodes.len();
        out.nodes.push(Some(node));
        out.parents.push(parent);
        out.owner[node] = Some(id);
        let children = parents.iter().rev().filter(|p| p.1 == Some(node));
        stack.extend(children.map(|p| (p.0, Some(id))));
    }
    for n in 0..scene.nodes.len() {
        let mut at = Some(n);
        while let Some(p) = at {
            if let Some(id) = out.owner[p] {
                out.owner[n] = Some(id);
                break;
            }
            at = scene.nodes[p].parent;
        }
    }
    for owner in &mut out.owner {
        // 挂在骨架之外的静止零件跟着根骨骼
        owner.get_or_insert(0);
    }
    Ok(out)
}

/// 各关节绑定时的变换。蒙皮的逆矩阵决定绑定姿势，其余关节按默认姿势跟随父关节。
pub(super) fn bind(scene: &Scene, joints: &Joints, world: &[DMat4]) -> Vec<DMat4> {
    let mut known = vec![None; scene.nodes.len()];
    for skin in &scene.skins {
        // 蒙皮空间与场景可以差一个整体旋转或缩放，用最靠近根的关节对齐。几个模型拼成的文件里，各部分
        // 的单位可以不同，大小和上一级差一倍以上的关节从自己开始重新对齐
        let above =
            |n: usize| std::iter::successors(scene.nodes[n].parent, |&n| scene.nodes[n].parent);
        let mut order: Vec<_> = skin.joints.iter().collect();
        order.sort_by_key(|j| above(j.0).count());
        let mut aligned: BTreeMap<usize, DMat4> = BTreeMap::new();
        let Some((top, inverse)) = order.first() else {
            continue;
        };
        let whole = world[*top] * *inverse;
        for (node, inverse) in order {
            let own = world[*node] * *inverse;
            let held = above(*node).find_map(|n| aligned.get(&n));
            let held = held.copied().unwrap_or(whole);
            let ratio = frame(&own).size / frame(&held).size;
            let align = if ratio.is_finite() && ratio > 1e-6 && !(0.5..=2.).contains(&ratio) {
                own
            } else {
                held
            };
            aligned.insert(*node, align);
            if inverse.determinant().abs() > f64::MIN_POSITIVE {
                known[*node].get_or_insert(align * inverse.inverse());
            }
        }
    }
    let mut out: Vec<DMat4> = vec![];
    for (node, parent) in joints.nodes.iter().zip(&joints.parents) {
        out.push(match node {
            None => DMat4::IDENTITY,
            Some(node) => known[*node].unwrap_or_else(|| {
                let above = parent.and_then(|p| Some((out[p], joints.nodes[p]?)));
                match above {
                    Some((bound, p)) => bound * world[p].inverse() * world[*node],
                    None => world[*node],
                }
            }),
        });
    }
    out
}

type Links = Vec<(usize, f64)>;
pub(super) struct Skinned {
    pub paint: usize,
    pub points: Vec<DVec3>,
    pub normals: Vec<DVec3>,
    pub uv: Vec<[f32; 2]>,
    pub links: Vec<Links>,
    pub faces: Vec<[u32; 3]>,
    shapes: Vec<(Vec<DVec3>, Vec<DVec3>)>,
}

/// 把网格摆到绑定姿势，权重改指向关节编号。
pub(super) fn skinned(
    scene: &Scene,
    part: &Part,
    joints: &Joints,
    rest: &[DMat4],
    world: &[DMat4],
) -> Skinned {
    let owner = joints.owner[part.node].unwrap_or(0);
    let rigid = match joints.nodes[owner] {
        Some(node) => rest[owner] * world[node].inverse() * world[part.node],
        None => world[part.node],
    };
    let skin = part.skin.map(|s| &scene.skins[s]);
    let palette: Vec<(usize, DMat4)> = skin.map_or(vec![], |skin| {
        let bones = skin.joints.iter();
        bones
            .map(|(node, inverse)| {
                let id = joints.owner[*node].unwrap_or(0);
                (id, rest[id] * *inverse)
            })
            .collect()
    });
    let count = part.positions.len();
    let mut out = Skinned {
        paint: part.paint,
        points: Vec::with_capacity(count),
        normals: Vec::with_capacity(count),
        uv: part.uv.clone(),
        links: Vec::with_capacity(count),
        faces: part.faces.clone(),
        shapes: vec![(vec![], vec![]); part.shapes.len()],
    };
    for i in 0..count {
        let valid = part.weights[i].iter().filter(|(j, _)| *j < palette.len());
        let total: f64 = valid.clone().map(|l| l.1).sum();
        let (m, links) = if total > 0. {
            let mut m = DMat4::ZERO;
            let mut links: Links = vec![];
            for (j, w) in valid {
                let (id, matrix) = palette[*j];
                m += matrix * (w / total);
                match links.iter_mut().find(|l| l.0 == id) {
                    Some(link) => link.1 += w / total,
                    None => links.push((id, w / total)),
                }
            }
            (m, links)
        } else {
            (rigid, vec![(owner, 1.)])
        };
        let linear = DMat3::from_mat4(m);
        // 法线用逆转置，镜像时保持朝外
        let turn = linear.inverse().transpose();
        let place = |p: DVec3, n: DVec3| (m.transform_point3(p), (turn * n).normalize_or(DVec3::Z));
        let (point, normal) = place(part.positions[i], part.normals[i]);
        out.points.push(point);
        out.normals.push(normal);
        for (shape, moved) in out.shapes.iter_mut().zip(&part.shapes) {
            let (p, n) = place(
                part.positions[i] + moved.positions[i],
                part.normals[i] + moved.normals[i],
            );
            shape.0.push(p);
            shape.1.push(n);
        }
        out.links.push(links);
    }
    let mirrored = palette.first().map_or(rigid, |p| p.1).determinant() < 0.;
    if mirrored {
        for face in &mut out.faces {
            face.swap(1, 2);
        }
    }
    out
}

/// 保留最大的四个权重并补足到 1，返回丢掉的比例。
fn trim(links: &mut Links) -> f64 {
    links.sort_by(|a, b| b.1.total_cmp(&a.1));
    let lost: f64 = links.iter().skip(4).map(|l| l.1).sum();
    links.truncate(4);
    links.retain(|l| l.1 > 1e-4);
    let total: f64 = links.iter().map(|l| l.1).sum();
    for link in links {
        link.1 /= total;
    }
    lost
}

/// 骨骼的父子关系。三维软件里的层级为摆姿势服务，这里改成只靠旋转就能还原动作的层级。
struct Tree<'a> {
    parents: Vec<Option<usize>>,
    /// 去掉的骨骼指向接替它的骨骼，留下的指向自己。
    into: Vec<usize>,
    load: Vec<f64>,
    rest: Vec<Frame>,
    poses: Vec<&'a [DMat4]>,
    moved: Vec<(usize, usize)>,
    /// 小于这个距离的位移忽略不计。
    slack: f64,
}

impl<'a> Tree<'a> {
    fn new(
        parents: &[Option<usize>],
        parts: &[Skinned],
        rest: &[DMat4],
        takes: &'a [Vec<Vec<DMat4>>],
        size: f64,
    ) -> Self {
        let mut load = vec![0.; parents.len()];
        for (bone, weight) in parts.iter().flat_map(|p| p.links.iter().flatten()) {
            load[*bone] += weight;
        }
        // 最多取两百多帧来判断，长动画不必逐帧看
        let count: usize = takes.iter().map(Vec::len).sum();
        let step = count.div_ceil(240).max(1);
        Self {
            parents: parents.to_vec(),
            into: (0..parents.len()).collect(),
            load,
            rest: rest.iter().map(frame).collect(),
            poses: takes
                .iter()
                .flatten()
                .step_by(step)
                .map(Vec::as_slice)
                .collect(),
            moved: vec![],
            slack: size * 0.004,
        }
    }

    fn alive(&self) -> impl Iterator<Item = usize> {
        (0..self.into.len()).filter(|&b| self.into[b] == b)
    }
    fn children(&self, bone: usize) -> impl Iterator<Item = usize> {
        self.alive().filter(move |&c| self.parents[c] == Some(bone))
    }
    /// 接替一根骨骼的最终骨骼。
    fn end(&self, mut bone: usize) -> usize {
        while self.into[bone] != bone {
            bone = self.into[bone];
        }
        bone
    }
    fn inside(&self, bone: usize, top: usize) -> bool {
        std::iter::successors(Some(bone), |&b| self.parents[b]).any(|b| b == top)
    }
    /// 一根骨骼连同后代带动的皮肤。
    fn carried(&self, top: usize) -> f64 {
        self.alive()
            .filter(|&b| self.inside(b, top))
            .map(|b| self.load[b])
            .sum()
    }
    /// `bone` 在 `parent` 的局部坐标里最多移动多远。
    fn slide(&self, bone: usize, parent: usize) -> f64 {
        let held = |b: &Frame, p: &Frame| p.turn.inverse() * (b.at - p.at);
        let still = held(&self.rest[bone], &self.rest[parent]);
        let moves = self
            .poses
            .iter()
            .map(|pose| held(&frame(&pose[bone]), &frame(&pose[parent])).distance(still));
        moves.fold(0., f64::max)
    }

    /// 去掉不带动皮肤的根，让真正移动身体的骨骼当根，它的位移才存得下。
    fn promote(&mut self) {
        loop {
            let root = self.alive().find(|&b| self.parents[b].is_none());
            let Some(root) = root else { return };
            let children: Vec<_> = self.children(root).collect();
            let main = children
                .iter()
                .copied()
                .max_by(|&a, &b| self.carried(a).total_cmp(&self.carried(b)));
            let Some(main) = main.filter(|_| self.load[root] == 0.) else {
                return;
            };
            for child in children {
                self.parents[child] = (child != main).then_some(main);
            }
            self.into[root] = main;
        }
    }

    /// 靠位移移动的骨骼改挂到相对静止的骨骼下，例如 IK 控制的脚挂到小腿。
    fn rehang(&mut self) {
        let mut loose: Vec<(f64, usize)> = self
            .alive()
            .filter_map(|b| Some((self.slide(b, self.parents[b]?), b)))
            .filter(|(slide, _)| *slide > self.slack)
            .collect();
        loose.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (slide, bone) in loose {
            let better = self
                .alive()
                .filter(|&p| !self.inside(p, bone) && self.load[p] > 0.)
                .map(|p| (self.slide(bone, p), p))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((least, parent)) = better
                && least < slide * 0.5
            {
                self.parents[bone] = Some(parent);
                self.moved.push((bone, parent));
            }
        }
    }

    /// 去掉仍靠位移移动、又不带动皮肤的末端骨骼，返回它们。
    fn helpers(&mut self) -> Vec<usize> {
        let mut gone = vec![];
        loop {
            let next = self.alive().find(|&b| {
                self.carried(b) == 0.
                    && self.parents[b].is_some_and(|p| self.slide(b, p) > self.slack)
            });
            let Some(top) = next else { return gone };
            let branch: Vec<_> = self.alive().filter(|&b| self.inside(b, top)).collect();
            let parent = self.parents[top].unwrap_or(top);
            for bone in branch {
                self.into[bone] = parent;
                gone.push(bone);
            }
        }
    }

    /// 超过上限时，从影响最小的末端骨骼开始并入父骨骼。
    fn reduce(&mut self, limit: usize) -> Vec<usize> {
        let mut gone = vec![];
        while self.alive().count() > limit {
            let least = self
                .alive()
                .filter(|&b| self.children(b).next().is_none())
                .filter_map(|b| Some((b, self.parents[b]?)))
                .min_by(|a, b| self.load[a.0].total_cmp(&self.load[b.0]));
            let Some((bone, parent)) = least else { break };
            self.load[parent] += self.load[bone];
            self.into[bone] = parent;
            gone.push(bone);
        }
        gone
    }

    /// 留下的骨骼，父骨骼总在前面。超过着色器上限时，带动皮肤多的分支先排，让更多皮肤由显卡计算。
    fn order(&self) -> Vec<usize> {
        if self.alive().count() > PALETTE {
            let mut open: Vec<usize> = self
                .alive()
                .filter(|&b| self.parents[b].is_none())
                .collect();
            let mut out = vec![];
            while let Some(at) = (0..open.len())
                .max_by(|&a, &b| self.carried(open[a]).total_cmp(&self.carried(open[b])))
            {
                let bone = open.swap_remove(at);
                out.push(bone);
                open.extend(self.children(bone));
            }
            return out;
        }
        let roots = self.alive().filter(|&b| self.parents[b].is_none());
        let mut stack: Vec<usize> = roots.collect();
        let mut out = vec![];
        while let Some(bone) = stack.pop() {
            out.push(bone);
            let mut children: Vec<_> = self.children(bone).collect();
            children.reverse();
            stack.extend(children);
        }
        out
    }
}

/// 换算后的骨架，用来从原动画求每根骨骼的旋转。
struct Rig {
    rest: Vec<Frame>,
    parents: Vec<Option<usize>>,
    /// 初始姿势里相对父骨骼的位置。
    offsets: Vec<DVec3>,
    /// 每根骨骼应当对准的子骨骼。
    aims: Vec<Option<usize>>,
}

/// 每根骨骼带动皮肤最多的子骨骼。离得太近的不用来定方向。
fn aims(
    parents: &[Option<usize>],
    load: &[f64],
    offsets: &[DVec3],
    size: f64,
) -> Vec<Option<usize>> {
    let mut carried = load.to_vec();
    for (i, parent) in parents.iter().enumerate().rev() {
        if let Some(p) = parent {
            carried[*p] += carried[i];
        }
    }
    let pick = |bone: usize| {
        (0..parents.len())
            .filter(|&c| parents[c] == Some(bone) && offsets[c].length() > size * 0.01)
            .max_by(|&a, &b| carried[a].total_cmp(&carried[b]))
    };
    (0..parents.len()).map(pick).collect()
}

/// 只用旋转还原的一帧，各骨骼在模型空间的朝向和位置。
type Solved = Vec<(DQuat, DVec3)>;

impl Rig {
    fn solve(&self, pose: &[Frame], aim: bool) -> Solved {
        let mut out: Solved = Vec::with_capacity(pose.len());
        for (i, joint) in pose.iter().enumerate() {
            let at = match self.parents[i] {
                Some(p) => {
                    let (turn, at): (DQuat, DVec3) = out[p];
                    at + turn * self.offsets[i]
                }
                None => joint.at,
            };
            let mut turn = joint.turn;
            if aim && let Some(child) = self.aims[i] {
                let now = (turn * self.offsets[child]).normalize_or_zero();
                let want = (pose[child].at - at).normalize_or_zero();
                if now.dot(want) > 0. {
                    turn = DQuat::from_rotation_arc(now, want) * turn;
                }
            }
            out.push((turn, at));
        }
        out
    }
}

#[derive(Default, Clone, Copy)]
struct Error {
    mean: f64,
    usual: f64,
    worst: f64,
}

/// 抽样的皮肤顶点，权重保持原样，用来和原动画比较。
struct Probe {
    points: Vec<(DVec3, Links)>,
}

impl Probe {
    fn new(parts: &[Skinned]) -> Self {
        let all = || parts.iter().flat_map(|p| p.points.iter().zip(&p.links));
        let step = all().count().div_ceil(800).max(1);
        Self {
            points: all().step_by(step).map(|(p, l)| (*p, l.clone())).collect(),
        }
    }

    /// 与原动画相比的误差，和偏离最大的顶点所属的骨骼。
    fn measure(
        &self,
        poses: &[Vec<DMat4>],
        rest: &[DMat4],
        solved: &[Solved],
        bones: &[Frame],
        table: &[usize],
    ) -> (Error, usize) {
        let undo: Vec<DMat4> = rest.iter().map(DMat4::inverse).collect();
        let step = poses.len().div_ceil(24).max(1);
        let mut errors = vec![];
        let mut worst = (0., 0);
        for (pose, solved) in poses.iter().zip(solved).step_by(step) {
            for (point, links) in &self.points {
                let mut before = DVec3::ZERO;
                let mut after = DVec3::ZERO;
                for &(joint, weight) in links {
                    let local = undo[joint].transform_point3(*point);
                    before += pose[joint].transform_point3(local) * weight;
                    let (turn, at) = solved[table[joint]];
                    let bone = &bones[table[joint]];
                    after += (at + turn * (bone.turn.inverse() * (*point - bone.at))) * weight;
                }
                let error = before.distance(after);
                errors.push(error);
                if error > worst.0 {
                    worst = (error, links.first().map_or(0, |l| table[l.0]));
                }
            }
        }
        errors.sort_by(f64::total_cmp);
        let error = Error {
            mean: errors.iter().sum::<f64>() / errors.len().max(1) as f64,
            usual: errors.get(errors.len() * 95 / 100).copied().unwrap_or(0.),
            worst: worst.0,
        };
        (error, worst.1)
    }
}

pub(super) fn label(name: &str, used: &mut BTreeSet<String>) -> String {
    let plain = name.trim().rsplit([':', '|']).next().unwrap_or(name);
    let clean: String = plain
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let clean = if clean.is_empty() {
        "bone".to_owned()
    } else {
        clean
    };
    let mut out = clean.clone();
    let mut n = 2;
    while !used.insert(out.to_ascii_lowercase()) {
        out = format!("{clean}_{n}");
        n += 1;
    }
    out
}

impl Model {
    /// `spare` 是合并骨骼时要空出来的位置，留给以后加的定位点。
    pub fn new(mut scene: Scene, opt: &Options, spare: usize) -> Result<Self> {
        let limit = opt.max_bones;
        ensure!(
            (PALETTE..=WIDE).contains(&limit),
            "骨骼上限需要在 {PALETTE} 到 {WIDE} 之间"
        );
        opt.choose(&mut scene)?;
        let basis = opt.basis(&scene);
        let world: Vec<_> = scene.rest().iter().map(|m| basis * *m).collect();
        let joints = hierarchy(&scene)?;
        let rest = bind(&scene, &joints, &world);
        let mut parts: Vec<_> = scene
            .parts
            .iter()
            .map(|p| skinned(&scene, p, &joints, &rest, &world))
            .collect();
        let mut report = Report {
            source_bones: joints.nodes.len(),
            ..Report::default()
        };

        let points = || parts.iter().flat_map(|p| &p.points);
        ensure!(points().all(|p| p.is_finite()), "模型含有无效坐标");
        let low = points().copied().reduce(DVec3::min).unwrap_or_default();
        let high = points().copied().reduce(DVec3::max).unwrap_or_default();
        let extent = high - low;
        let scale = opt.factor(extent.z)?;
        report.scale = scale;
        report.size = (extent * scale).to_array();

        let probe = Probe::new(&parts);
        for links in parts.iter_mut().flat_map(|p| &mut p.links) {
            report.crowded += usize::from(links.len() > 4);
            report.dropped_weight = report.dropped_weight.max(trim(links));
        }
        let names: Vec<&str> = joints
            .nodes
            .iter()
            .map(|n| n.map_or("root", |n| scene.nodes[n].name.as_str()))
            .collect();
        let takes: Vec<Vec<Vec<DMat4>>> = scene
            .takes
            .iter()
            .map(|take| {
                let poses = take.poses.iter();
                poses
                    .map(|pose| {
                        let world = scene.world(pose);
                        let place =
                            |n: &Option<usize>| n.map_or(DMat4::IDENTITY, |n| basis * world[n]);
                        joints.nodes.iter().map(place).collect()
                    })
                    .collect()
            })
            .collect();
        ensure!(
            takes.iter().flatten().flatten().all(DMat4::is_finite),
            "动画含有无效数值"
        );

        let still = joints.nodes[0].is_none();
        let mut tree = Tree::new(&joints.parents, &parts, &rest, &takes, extent.max_element());
        if !still {
            tree.promote();
        }
        tree.rehang();
        report.moved = tree
            .moved
            .iter()
            .filter(|(b, _)| tree.into[*b] == *b)
            .map(|(b, p)| (names[*b].to_owned(), names[*p].to_owned()))
            .collect();
        report.helpers = tree
            .helpers()
            .iter()
            .map(|&b| names[b].to_owned())
            .collect();
        let gone = tree.reduce(if opt.reduce { limit - spare } else { limit });
        if !gone.is_empty() && !opt.reduce {
            let list: Vec<_> = gone.iter().map(|&b| names[b]).collect();
            let (count, list) = (tree.alive().count() + gone.len(), list.join("、"));
            ensure!(
                limit >= WIDE || count > WIDE,
                "模型有 {count} 根骨骼，上限是 {limit}。游戏装有 limits 插件时可以把 max_bones 设为 {WIDE}，保留全部骨骼。也可以打开 reduce，把影响最小的 {} 根并入父骨骼：{list}",
                gone.len()
            );
            bail!(
                "模型有 {count} 根骨骼，上限是 {limit}。打开 reduce 可以把影响最小的 {} 根并入父骨骼：{list}",
                gone.len()
            );
        }
        report.merged = gone.iter().map(|&b| names[b].to_owned()).collect();
        let kept = tree.order();
        let mut table = vec![0; names.len()];
        for (joint, id) in table.iter_mut().enumerate() {
            let last = tree.end(joint);
            *id = kept
                .iter()
                .position(|&k| k == last)
                .context("骨架层级不完整")?;
        }
        let parents: Vec<Option<usize>> = kept
            .iter()
            .map(|&b| tree.parents[b].map(|p| table[p]))
            .collect();
        for links in parts.iter_mut().flat_map(|p| &mut p.links) {
            let mut merged: Links = vec![];
            for (bone, weight) in links.drain(..) {
                let bone = table[bone];
                match merged.iter_mut().find(|l| l.0 == bone) {
                    Some(link) => link.1 += weight,
                    None => merged.push((bone, weight)),
                }
            }
            *links = merged;
        }

        report.bones = kept.len();
        let frames: Vec<Frame> = kept.iter().map(|&b| frame(&rest[b])).collect();
        let mut used = BTreeSet::new();
        let mut bones = vec![];
        let mut offsets = vec![];
        for (i, &b) in kept.iter().enumerate() {
            let (turn, position) = match parents[i] {
                Some(p) => {
                    let up = frames[p].turn.inverse();
                    (up * frames[i].turn, up * (frames[i].at - frames[p].at))
                }
                None => (frames[i].turn, frames[i].at),
            };
            offsets.push(position);
            bones.push(Bone {
                name: label(names[b], &mut used),
                parent: parents[i].map_or(-1, |p| p as i32),
                axes: Mat3::from_quat(turn.as_quat()).to_cols_array(),
                position: (position * scale).as_vec3().to_array(),
            });
        }
        let mut load = vec![0.; bones.len()];
        for (bone, weight) in parts.iter().flat_map(|p| p.links.iter().flatten()) {
            load[*bone] += weight;
        }
        report.idle = bones
            .iter()
            .zip(&load)
            .filter(|(_, load)| **load == 0.)
            .map(|(b, _)| b.name.clone())
            .collect();

        let rig = Rig {
            rest: frames,
            aims: aims(&parents, &load, &offsets, extent.max_element()),
            parents,
            offsets,
        };
        let mut motions = vec![];
        for (take, poses) in scene.takes.iter().zip(&takes) {
            let source: Vec<Vec<Frame>> = poses
                .iter()
                .map(|pose| kept.iter().map(|&b| frame(&pose[b])).collect())
                .collect();
            // 用父骨骼的转动去追子骨骼的位移，对有的动画更准，对有的更差，按皮肤误差选
            let best = [false, true].map(|aim| {
                let solved: Vec<_> = source.iter().map(|pose| rig.solve(pose, aim)).collect();
                let error = probe.measure(poses, &rest, &solved, &rig.rest, &table);
                (error, solved)
            });
            let [plain, aimed] = best;
            let ((error, bone), solved) = if aimed.0.0.mean < plain.0.0.mean * 0.95 {
                aimed
            } else {
                plain
            };
            let (motion, mut track) = motion(take, &source, &rig, &solved, scale, opt)?;
            track.error_cm = error.worst * scale * 100.;
            track.usual_cm = error.usual * scale * 100.;
            track.error_bone.clone_from(&bones[bone].name);
            if track.stretch > 1. {
                track.stretch_bone = names[kept[track.stretch_id]].to_owned();
            }
            motions.push(motion);
            report.clips.push(track);
        }

        report.triangles = parts.iter().map(|p| p.faces.len()).sum();
        // 各部分的形变种类可以不同，统一成同一个顺序，形变帧的编号才一致
        for shape in scene.parts.iter().flat_map(|p| &p.shapes) {
            if !report.shapes.contains(&shape.name) {
                report.shapes.push(shape.name.clone());
            }
        }
        let shaped = parts.iter().zip(&scene.parts);
        let pieces = shaped.map(|(p, source)| {
            let find = |name: &String| source.shapes.iter().position(|s| s.name == *name);
            let order: Vec<_> = report.shapes.iter().map(find).collect();
            piece(
                p,
                scale,
                if source.shapes.is_empty() {
                    &[]
                } else {
                    &order
                },
            )
        });
        let pieces = pieces.collect();
        Ok(Self {
            bones,
            pieces,
            paints: scene.paints,
            motions,
            report,
        })
    }
}

/// `order` 是每种形变在这一部分里的位置，没有的保持原样。
fn piece(part: &Skinned, scale: f64, order: &[Option<usize>]) -> Piece {
    let corner = |i: u32| {
        let i = i as usize;
        Corner {
            position: (part.points[i] * scale).as_vec3().to_array(),
            normal: part.normals[i].as_vec3().to_array(),
            uv: part.uv[i],
            weights: part.links[i].iter().map(|&(b, w)| (b, w as f32)).collect(),
        }
    };
    let shape = |at: &Option<usize>| {
        let still = (&part.points, &part.normals);
        let (points, normals) = at.map_or(still, |i| (&part.shapes[i].0, &part.shapes[i].1));
        let corners = part.faces.iter().flatten().map(|&i| i as usize);
        corners
            .map(|i| {
                (
                    (points[i] * scale).as_vec3().to_array(),
                    normals[i].as_vec3().to_array(),
                )
            })
            .collect()
    };
    Piece {
        paint: part.paint,
        triangles: part.faces.iter().map(|f| f.map(corner)).collect(),
        shapes: order.iter().map(shape).collect(),
    }
}

fn motion(
    take: &Take,
    source: &[Vec<Frame>],
    rig: &Rig,
    solved: &[Solved],
    scale: f64,
    opt: &Options,
) -> Result<(Motion, Track)> {
    let (first, last) = source.first().zip(source.last()).context("动画没有帧")?;
    let travel = last[0].at - first[0].at;
    let level = DVec3::new(travel.x, travel.y, 0.);
    let turned = first
        .iter()
        .zip(last)
        .map(|(a, b)| a.turn.angle_between(b.turn));
    let looped =
        source.len() > 2 && turned.fold(0., f64::max) < 0.05 && travel.z.abs() * scale < 0.02;
    let mut track = Track {
        name: take.name.clone(),
        frames: source.len(),
        seconds: take.seconds,
        looped,
        travel: level.length() * scale,
        error_cm: 0.,
        usual_cm: 0.,
        error_bone: String::new(),
        stretch: 1.,
        stretch_bone: String::new(),
        stretch_id: 0,
    };
    let mut frames: Vec<(DVec3, Vec<DQuat>)> = vec![];
    for (step, (pose, solved)) in source.iter().zip(solved).enumerate() {
        let mut turns: Vec<DQuat> = vec![];
        for (i, joint) in pose.iter().enumerate() {
            let turn = match rig.parents[i] {
                Some(p) => solved[p].0.inverse() * solved[i].0,
                None => solved[i].0,
            };
            // q 和 -q 是同一个朝向，逐帧取较近的一个，插值时不会绕远路
            let before = frames.last().map(|f| f.1[i]);
            let turn = turn.normalize();
            turns.push(match before {
                Some(before) if before.dot(turn) < 0. => -turn,
                _ => turn,
            });
            let ratio = joint.size / rig.rest[i].size;
            let ratio = if ratio < 1. { 1. / ratio } else { ratio };
            if ratio.is_finite() && ratio > track.stretch + 1e-3 {
                track.stretch = ratio;
                track.stretch_id = i;
            }
        }
        let mut shift = solved[0].1 - rig.rest[0].at;
        if opt.in_place {
            let part = step as f64 / (source.len() - 1).max(1) as f64;
            shift -= level * part;
        }
        frames.push((shift * scale, turns));
    }
    Ok((
        Motion {
            name: take.name.clone(),
            seconds: take.seconds,
            looped,
            frames,
        },
        track,
    ))
}
