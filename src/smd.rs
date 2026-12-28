/*
 * [INPUT]: 网格几何、骨架和动画，或 SMD 文本
 * [OUTPUT]: Valve SMD 文本，以及解析后的骨骼、姿势和三角面
 * [POS]: 与三维软件交换蒙皮模型和动画的格式层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Bone, Catalog, Clip, Skeleton};
use anyhow::{Context, Result, bail, ensure};
use glam::{DQuat, DVec3, EulerRot, Mat3, Quat, Vec3};
use std::{collections::BTreeSet, f64::consts::FRAC_1_SQRT_2, fmt::Write};

/// SMD 中 1 个单位对应 0.1 米，与 OpenBRF 导出的文件一致。
const SCALE: f64 = 10.;

/// 模型坐标与 BRF 相同，骨骼的局部轴则沿用 OpenBRF 的约定，互相导入时动作才一致。
/// 约定是交换局部 X、Y 轴并反转 Z 轴，等于绕 (1, 1, 0) 转半圈，做两次就还原。
const AXES: DQuat = DQuat::from_xyzw(FRAC_1_SQRT_2, FRAC_1_SQRT_2, 0., 0.);

#[derive(Clone, Copy, Debug)]
pub(crate) struct Joint {
    pub turn: DQuat,
    pub position: DVec3,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Corner {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    /// V 轴与 BRF 磁盘上的方向相反。
    pub uv: [f32; 2],
    /// 骨骼编号和权重，合计为 1。
    pub weights: Vec<(usize, f32)>,
}

impl Joint {
    /// 在 BRF 与 SMD 的局部轴之间换算，来回相同。根骨骼的位置和父级一侧属于模型空间。
    fn convert(self, root: bool) -> Self {
        let parent = if root { DQuat::IDENTITY } else { AXES };
        Self {
            turn: (parent * self.turn * AXES).normalize(),
            position: parent * self.position,
        }
    }
}

/// 坐标已换成 BRF 的单位和局部轴。
#[derive(Default)]
pub(crate) struct Smd {
    pub bones: Vec<(String, i32)>,
    /// 时间与各骨骼相对父骨骼的姿势。
    pub poses: Vec<(i32, Vec<Joint>)>,
    pub triangles: Vec<(String, [Corner; 3])>,
}

pub(crate) fn rest(bone: &Bone) -> Joint {
    let turn = Quat::from_mat3(&Mat3::from_cols_array(&bone.axes)).normalize();
    Joint {
        turn: turn.as_dquat(),
        position: Vec3::from(bone.position).as_dvec3(),
    }
}

fn name(text: &str) -> &str {
    if text.is_empty() { "none" } else { text }
}

impl Smd {
    pub fn text(&self) -> Result<String> {
        let mut out = String::from("version 1\nnodes\n");
        for (id, (name, parent)) in self.bones.iter().enumerate() {
            ensure!(!name.contains(['"', '\n']), "骨骼名 {name} 含有引号或换行");
            writeln!(out, "{id} \"{name}\" {parent}")?;
        }
        out.push_str("end\nskeleton\n");
        for (time, joints) in &self.poses {
            writeln!(out, "time {time}")?;
            for (id, joint) in joints.iter().enumerate() {
                let joint = joint.convert(self.bones[id].1 < 0);
                let p = joint.position * SCALE;
                let (z, y, x) = joint.turn.to_euler(EulerRot::ZYX);
                writeln!(
                    out,
                    "{id} {:.6} {:.6} {:.6} {x:.6} {y:.6} {z:.6}",
                    p.x, p.y, p.z
                )?;
            }
        }
        out.push_str("end\n");
        if self.triangles.is_empty() {
            return Ok(out);
        }
        out.push_str("triangles\n");
        for (material, corners) in &self.triangles {
            writeln!(out, "{}", name(material))?;
            for c in corners {
                let p = Vec3::from(c.position).as_dvec3() * SCALE;
                let [nx, ny, nz] = c.normal;
                let [u, v] = c.uv;
                let first = c.weights.first().map_or(0, |w| w.0);
                write!(out, "{first} {:.6} {:.6} {:.6} ", p.x, p.y, p.z)?;
                write!(out, "{nx:.6} {ny:.6} {nz:.6} {u:.6} {v:.6}")?;
                if !c.weights.is_empty() {
                    write!(out, " {}", c.weights.len())?;
                }
                for (bone, weight) in &c.weights {
                    write!(out, " {bone} {weight:.6}")?;
                }
                out.push('\n');
            }
        }
        out.push_str("end\n");
        Ok(out)
    }

    pub fn parse(text: &str) -> Result<Self> {
        let mut lines = text
            .trim_start_matches('\u{feff}')
            .lines()
            .enumerate()
            .map(|(i, l)| (i + 1, l.trim()))
            .filter(|(_, l)| {
                !l.is_empty() && !["//", "#", ";"].iter().any(|mark| l.starts_with(mark))
            });
        let mut next = || lines.next().context("SMD 不完整，缺少 end");
        let mut smd = Self::default();
        let (_, head) = next()?;
        ensure!(
            head.split_whitespace().eq(["version", "1"]),
            "不是 SMD 第 1 版的文件"
        );
        while let Ok((_, section)) = next() {
            match section {
                "nodes" => smd.nodes(&mut next)?,
                "skeleton" => smd.skeleton(&mut next)?,
                "triangles" => smd.faces(&mut next)?,
                // 表情等其余段落与战团无关
                _ => while next()?.1 != "end" {},
            }
        }
        ensure!(!smd.bones.is_empty(), "SMD 没有骨骼");
        ensure!(!smd.poses.is_empty(), "SMD 没有骨架姿势");
        Ok(smd)
    }

    fn nodes<'a>(&mut self, next: &mut impl FnMut() -> Result<(usize, &'a str)>) -> Result<()> {
        loop {
            let (at, line) = next()?;
            if line == "end" {
                return Ok(());
            }
            let row = || {
                let (id, rest) = line.split_once('"')?;
                let (name, parent) = rest.rsplit_once('"')?;
                let id = id.trim().parse::<usize>().ok()?;
                Some((id, name.to_owned(), parent.trim().parse::<i32>().ok()?))
            };
            let (id, name, parent) = row().with_context(|| format!("第 {at} 行的骨骼无效"))?;
            ensure!(id == self.bones.len(), "第 {at} 行的骨骼编号不连续");
            ensure!(id < 1024, "骨骼过多");
            self.bones.push((name, parent));
        }
    }

    fn skeleton<'a>(&mut self, next: &mut impl FnMut() -> Result<(usize, &'a str)>) -> Result<()> {
        let blank = Joint {
            turn: DQuat::IDENTITY,
            position: DVec3::ZERO,
        };
        loop {
            let (at, line) = next()?;
            if line == "end" {
                return Ok(());
            }
            if let Some(time) = line.strip_prefix("time") {
                let time = time.trim().parse::<i32>();
                let time = time.with_context(|| format!("第 {at} 行的时间无效"))?;
                // 没有写出的骨骼沿用上一帧
                let joints = match self.poses.last() {
                    Some((last, joints)) => {
                        ensure!(time > *last, "第 {at} 行的时间没有递增");
                        joints.clone()
                    }
                    None => vec![blank; self.bones.len()],
                };
                self.poses.push((time, joints));
                continue;
            }
            let v = numbers(line, at)?;
            let [id, x, y, z, a, b, c] = v[..] else {
                bail!("第 {at} 行的骨骼姿势应有 7 个数")
            };
            let (_, joints) = self.poses.last_mut().context("姿势缺少 time")?;
            let known = (0. ..joints.len() as f64).contains(&id);
            ensure!(known, "第 {at} 行的骨骼编号越界");
            let id = id as usize;
            let joint = Joint {
                turn: DQuat::from_euler(EulerRot::ZYX, c, b, a),
                position: DVec3::new(x, y, z) / SCALE,
            };
            joints[id] = joint.convert(self.bones[id].1 < 0);
        }
    }

    fn faces<'a>(&mut self, next: &mut impl FnMut() -> Result<(usize, &'a str)>) -> Result<()> {
        loop {
            let (_, material) = next()?;
            if material == "end" {
                return Ok(());
            }
            let corners = [
                self.corner(next()?)?,
                self.corner(next()?)?,
                self.corner(next()?)?,
            ];
            self.triangles.push((material.to_owned(), corners));
        }
    }

    fn corner(&self, (at, line): (usize, &str)) -> Result<Corner> {
        let v = numbers(line, at)?;
        ensure!(v.len() >= 9, "第 {at} 行的顶点应有 9 个以上的数");
        let links = v.get(9).map_or(0, |n| n.clamp(0., 1024.) as usize);
        // 静态模型的行里没有权重数量这一列
        let pairs = match links {
            0 => Some(&[][..]),
            _ => v.get(10..10 + links * 2),
        };
        let pairs = pairs.with_context(|| format!("第 {at} 行的权重不完整"))?;
        let mut weights: Vec<(usize, f64)> = vec![];
        let mut add = |bone: f64, weight: f64| -> Result<()> {
            let known = (0. ..self.bones.len() as f64).contains(&bone);
            ensure!(known, "第 {at} 行的骨骼编号越界");
            let bone = bone as usize;
            match weights.iter_mut().find(|w| w.0 == bone) {
                Some(old) => old.1 += weight,
                None if weight > 0. => weights.push((bone, weight)),
                None => {}
            }
            Ok(())
        };
        let pairs = pairs.as_chunks::<2>().0;
        for &[bone, weight] in pairs {
            add(bone, weight)?;
        }
        // 权重合计不足 1 时，其余归行首的骨骼
        let missing = 1. - pairs.iter().map(|p| p[1]).sum::<f64>();
        if missing > 1e-5 {
            add(v[0], missing)?;
        }
        // 战团每个顶点最多受 4 根骨骼影响，保留最大的
        weights.sort_by(|a, b| b.1.total_cmp(&a.1));
        weights.truncate(4);
        let sum: f64 = weights.iter().map(|w| w.1).sum();
        let position = DVec3::new(v[1], v[2], v[3]) / SCALE;
        let normal = DVec3::new(v[4], v[5], v[6]).normalize_or_zero();
        Ok(Corner {
            position: position.as_vec3().to_array(),
            normal: normal.as_vec3().to_array(),
            uv: [v[7] as f32, v[8] as f32],
            weights: weights
                .into_iter()
                .map(|(bone, w)| (bone, (w / sum) as f32))
                .collect(),
        })
    }
}

fn numbers(line: &str, at: usize) -> Result<Vec<f64>> {
    line.split_whitespace()
        .map(|w| w.parse::<f64>().ok().filter(|v| v.is_finite()))
        .collect::<Option<_>>()
        .with_context(|| format!("第 {at} 行含有无效数字"))
}

/// 没有蒙皮的网格挂在这根骨骼上。
pub(crate) const STATIC: &str = "root";

fn nodes(skeleton: &Skeleton) -> Smd {
    Smd {
        bones: skeleton
            .bones
            .iter()
            .map(|b| (b.name.clone(), b.parent))
            .collect(),
        poses: vec![(0, skeleton.bones.iter().map(rest).collect())],
        triangles: vec![],
    }
}

/// 动画的每一帧加 1，时间 0 留给骨架的初始姿势，与 OpenBRF 一致。
fn frames(skeleton: &Skeleton, clip: &Clip) -> Vec<(i32, Vec<Joint>)> {
    let turns = clip.rotations.iter().flatten().map(|k| k.0);
    let times: BTreeSet<i32> = turns.chain(clip.translation.iter().map(|k| k.0)).collect();
    let pose = |&time: &i32| {
        let at = time as f32;
        let joints = skeleton.bones.iter().enumerate().map(|(i, bone)| {
            let mut joint = rest(bone);
            if let Some(turn) = clip.turn(i, at) {
                joint.turn = turn.as_dquat();
            }
            if bone.parent < 0 {
                joint.position += clip.shift(at).as_dvec3();
            }
            joint
        });
        (time + 1, joints.collect())
    };
    times.iter().map(pose).collect()
}

impl Catalog {
    /// 省略名称时用原版的人物或马骨架。其他骨架只在没有别的选择时使用，
    /// 同样骨骼数的骨架可能属于体型不同的种族。
    fn rig(&self, name: Option<&str>, fits: impl Fn(usize) -> bool) -> Result<&Skeleton> {
        let all = || self.skeletons.iter().map(|s| &s.record);
        let named = |name: &str| all().find(|s| s.name.eq_ignore_ascii_case(name));
        if let Some(name) = name {
            return named(name).with_context(|| format!("找不到骨架 {name}"));
        }
        let usual = ["skel_human", "skel_horse"].into_iter().filter_map(named);
        if let Some(found) = usual.into_iter().find(|s| fits(s.bones.len())) {
            return Ok(found);
        }
        let others: Vec<_> = all().filter(|s| fits(s.bones.len())).collect();
        match others[..] {
            [only] => Ok(only),
            [] => bail!("没有骨骼数量相符的骨架，请指定含 CommonRes 的本体目录"),
            _ => {
                let names: Vec<_> = others.iter().map(|s| s.name.as_str()).collect();
                bail!("请指定骨架，可选 {}", names.join("、"))
            }
        }
    }

    /// 一组网格最可能使用的骨架。外来模型的骨架与网格同名，马的部件按装备表判断，其余人物优先。
    /// `count` 是网格用到的骨骼数。
    pub(crate) fn rig_of(&self, meshes: &[usize], count: usize) -> Result<&Skeleton> {
        let named = |name: &str| {
            let mut all = self.skeletons.iter().map(|s| &s.record);
            all.find(|s| s.name.eq_ignore_ascii_case(name))
        };
        let own = meshes.iter().find_map(|&id| {
            let name = &self.meshes.get(id)?.record.name;
            named(&format!("skel_{}", name.split('.').next()?))
        });
        if let Some(own) = own.filter(|s| s.bones.len() >= count) {
            return Ok(own);
        }
        // 马的部件可能只用到编号小的骨骼，光看数量会错认成人物
        let mut mounts = self.roster.items.iter().filter(|it| it.slot == "horse");
        let horse = mounts.any(|it| {
            let mut parts = it.models.iter().flat_map(|m| &m.parts);
            parts.any(|p| meshes.contains(p))
        });
        self.rig(horse.then_some("skel_horse"), |bones| bones >= count)
    }

    /// 把网格写成 SMD 文本，返回文本和使用的骨架名。省略骨架时按 `rig_of` 判断。
    pub fn smd(
        &self,
        meshes: &[usize],
        frame: u32,
        skeleton: Option<&str>,
    ) -> Result<(String, Option<String>)> {
        ensure!(!meshes.is_empty(), "请选择网格");
        let mut triangles = vec![];
        for &id in meshes {
            let geo = self.frame(id, frame)?;
            let material = &self.meshes[id].record.material;
            let corner = |&i: &u32| {
                let i = i as usize;
                let three = |v: &[f32]| std::array::from_fn(|k| v[i * 3 + k]);
                let links = 4 * i..(4 * i + 4).min(geo.weights.len());
                let links = links.filter(|&k| geo.weights[k] > 0.);
                Corner {
                    position: three(&geo.positions),
                    normal: three(&geo.normals),
                    uv: [geo.uv[i * 2], geo.uv[i * 2 + 1]],
                    weights: links
                        .map(|k| (geo.joints[k] as usize, geo.weights[k]))
                        .collect(),
                }
            };
            let faces = geo.indices.as_chunks::<3>().0;
            triangles.extend(
                faces
                    .iter()
                    .map(|f| (material.clone(), f.each_ref().map(corner))),
            );
        }
        let links = triangles
            .iter()
            .flat_map(|(_, c)| c)
            .flat_map(|c| &c.weights);
        let count = links.map(|w| w.0 + 1).max();
        let (mut smd, used) = match count {
            Some(count) => {
                let skeleton = match skeleton {
                    Some(name) => self.rig(Some(name), |_| true)?,
                    None => self.rig_of(meshes, count)?,
                };
                ensure!(
                    count <= skeleton.bones.len(),
                    "网格用到第 {} 根骨骼，骨架 {} 只有 {} 根",
                    count,
                    skeleton.name,
                    skeleton.bones.len()
                );
                (nodes(skeleton), Some(skeleton.name.clone()))
            }
            None => {
                let mut smd = Smd::default();
                smd.bones.push((STATIC.to_owned(), -1));
                let still = Joint {
                    turn: DQuat::IDENTITY,
                    position: DVec3::ZERO,
                };
                smd.poses.push((0, vec![still]));
                (smd, None)
            }
        };
        smd.triangles = triangles;
        Ok((smd.text()?, used))
    }

    /// 把动画写成 SMD 文本，返回文本和使用的骨架名。只写 BRF 中存在的帧，帧号加 1。
    pub fn motion_smd(&self, id: usize, skeleton: Option<&str>) -> Result<(String, String)> {
        let clip = self.clip(id)?;
        let count = clip.rotations.len();
        let skeleton = self.rig(skeleton, |bones| bones == count)?;
        ensure!(
            skeleton.bones.len() == count,
            "动画有 {count} 根骨骼，骨架 {} 有 {} 根",
            skeleton.name,
            skeleton.bones.len()
        );
        let mut smd = nodes(skeleton);
        smd.poses.extend(frames(skeleton, &clip));
        Ok((smd.text()?, skeleton.name.clone()))
    }
}
