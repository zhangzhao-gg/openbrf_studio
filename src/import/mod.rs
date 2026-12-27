/*
 * [INPUT]: 带骨骼动画的 GLB、glTF、FBX 或 SMD 文件
 * [OUTPUT]: 与格式无关的 Scene，以及换算成 BRF 约定的 Model 和损失报告
 * [POS]: 外来模型的读取入口，写入由 transfer 负责
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod fbx;
mod gltf;
mod model;
mod smd;

use anyhow::{Context, Result, bail};
use glam::{DMat4, DVec3};
pub(crate) use model::{Model, Motion};
pub use model::{Options, Report, Track};
use std::path::Path;

/// 引擎能容纳的骨骼数。WSE2 1.1.1.8 起为 64，原版战团为 32。
pub const BONES: usize = 64;
/// 着色器一次能用的骨骼数。编号更大的骨骼由 CPU 计算蒙皮。
pub const PALETTE: usize = 32;

pub(crate) struct Node {
    pub name: String,
    pub parent: Option<usize>,
    /// 未播放动画时相对父节点的变换。
    pub local: DMat4,
}

/// 关节节点与它的逆绑定矩阵。
pub(crate) struct Skin {
    pub joints: Vec<(usize, DMat4)>,
}

pub(crate) struct Part {
    pub node: usize,
    pub skin: Option<usize>,
    pub paint: usize,
    pub positions: Vec<DVec3>,
    pub normals: Vec<DVec3>,
    /// V 轴向下，与图片的行方向相同。
    pub uv: Vec<[f32; 2]>,
    /// 每个顶点受哪些关节影响，编号指向 Skin::joints。
    pub weights: Vec<Vec<(usize, f64)>>,
    pub faces: Vec<[u32; 3]>,
    pub shapes: Vec<Offsets>,
}

/// 一种形变，每个顶点相对原位的偏移。
pub(crate) struct Offsets {
    pub name: String,
    pub positions: Vec<DVec3>,
    pub normals: Vec<DVec3>,
}

pub(crate) struct Paint {
    pub name: String,
    /// PNG、JPEG 或 DDS 的原始字节。
    pub image: Option<Vec<u8>>,
    pub color: [f32; 4],
    pub cutout: bool,
}

/// 按固定帧率取样的一段动画，每帧保存全部节点的局部变换。
pub(crate) struct Take {
    pub name: String,
    pub poses: Vec<Vec<DMat4>>,
}

#[derive(Default)]
pub(crate) struct Scene {
    pub nodes: Vec<Node>,
    pub skins: Vec<Skin>,
    pub parts: Vec<Part>,
    pub paints: Vec<Paint>,
    pub takes: Vec<Take>,
    /// 换到 BRF 坐标：X 向右，Y 向前，Z 向上，单位米。
    pub basis: DMat4,
}

/// Y 轴向上、面朝 Z 轴的坐标系换到 BRF。旋转，不镜像。
fn upright() -> DMat4 {
    DMat4::from_cols(
        glam::DVec4::NEG_X,
        glam::DVec4::Z,
        glam::DVec4::Y,
        glam::DVec4::W,
    )
}

impl Scene {
    pub fn open(file: &Path, fps: f64) -> Result<Self> {
        let kind = file.extension().and_then(|e| e.to_str()).unwrap_or("");
        let scene = match kind.to_ascii_lowercase().as_str() {
            "glb" | "gltf" => gltf::open(file, fps),
            "fbx" => fbx::open(file, fps),
            "smd" => smd::open(file),
            _ => bail!("支持 .glb、.gltf、.fbx 和 .smd，不支持 {}", file.display()),
        };
        scene.with_context(|| format!("无法读取 {}", file.display()))
    }

    /// 每个节点在场景中的变换。父节点可以排在子节点之后。
    pub fn world(&self, locals: &[DMat4]) -> Vec<DMat4> {
        let mut done: Vec<Option<DMat4>> = vec![None; self.nodes.len()];
        for start in 0..self.nodes.len() {
            let mut chain = vec![];
            let mut at = Some(start);
            while let Some(n) = at
                && done[n].is_none()
            {
                chain.push(n);
                at = self.nodes[n].parent;
            }
            let mut world = at.and_then(|n| done[n]).unwrap_or(DMat4::IDENTITY);
            for n in chain.into_iter().rev() {
                world *= locals[n];
                done[n] = Some(world);
            }
        }
        done.into_iter().map(Option::unwrap_or_default).collect()
    }

    pub fn rest(&self) -> Vec<DMat4> {
        self.world(&self.nodes.iter().map(|n| n.local).collect::<Vec<_>>())
    }
}

/// 从 0 开始、含首尾两端的取样时刻。
fn samples(seconds: f64, fps: f64) -> impl Iterator<Item = f64> {
    let count = (seconds * fps).round().max(0.) as usize;
    (0..=count).map(move |i| (i as f64 / fps).min(seconds))
}
