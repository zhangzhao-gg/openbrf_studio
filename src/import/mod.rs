/*
 * [INPUT]: 带骨骼动画的 GLB、glTF、FBX 或 SMD 文件
 * [OUTPUT]: 与格式无关的 Scene，以及换算成 BRF 约定的 Model 和损失报告
 * [POS]: 外来模型的读取入口，写入由 transfer 负责
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod accessor;
mod fbx;
mod gltf;
mod model;
mod parts;
mod slots;
mod smd;

use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DVec3};
pub(crate) use model::{Model, Motion, Piece};
pub use model::{Options, Report, Track};
pub(crate) use parts::{Course, Machine, Place};
pub(crate) use slots::arrange;
pub use slots::{Found, Grips};
use std::path::{Component, Path, PathBuf};

/// 引擎能容纳的骨骼数。WSE2 1.1.1.8 起为 64，原版战团为 32。
pub const BONES: usize = 64;
/// 装有插件加载器的 limits 插件时能容纳的骨骼数，也是顶点格式能表示的上限。
pub const WIDE: usize = 255;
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
    /// PNG、JPEG、WebP 或 DDS 的原始字节。
    pub image: Option<Vec<u8>>,
    pub color: [f32; 4],
    pub cutout: bool,
    /// 模型写了贴图，却没有读到图片。
    pub lost: Option<Lost>,
}

pub(crate) enum Lost {
    /// 不在模型旁边的文件。
    File(String),
    /// 读不了的图片格式，写扩展名。
    Kind(String),
}

/// 按固定帧率取样的一段动画，每帧保存全部节点的局部变换。
pub(crate) struct Take {
    pub name: String,
    pub seconds: f64,
    pub poses: Vec<Vec<DMat4>>,
}

#[derive(Default)]
pub(crate) struct Scene {
    pub nodes: Vec<Node>,
    pub skins: Vec<Skin>,
    pub parts: Vec<Part>,
    pub paints: Vec<Paint>,
    pub takes: Vec<Take>,
    /// 只改变形变、没有带动节点的动画。
    pub morphs: Vec<String>,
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

/// 模型引用的旁边文件。文件里的路径不可信，只接受所在目录之内的，否则按文件名在同一目录找。
fn beside(model: &Path, name: &str) -> Option<PathBuf> {
    let folder = model.parent().filter(|p| !p.as_os_str().is_empty());
    let base = folder.unwrap_or(Path::new(".")).canonicalize().ok()?;
    let name = name.replace('\\', "/");
    let inside = |path: &Path| {
        let plain = path.components().all(|c| matches!(c, Component::Normal(_)));
        let real = plain.then(|| base.join(path).canonicalize().ok())??;
        (real.starts_with(&base) && real.is_file()).then_some(real)
    };
    let last = name.rsplit('/').next()?;
    // 冒号在 Windows 上会指向其他盘或数据流
    if name.contains(':') && last.contains(':') {
        return None;
    }
    inside(Path::new(&name)).or_else(|| inside(Path::new(last)))
}

/// 文件里的数据可以被重复引用，几千字节也能展开到耗尽内存，所以按展开后的大小限制总量。
struct Budget {
    /// 整个文件最多取样多少个节点姿势，每个占 128 字节。
    poses: usize,
    bytes: usize,
}

impl Budget {
    fn new() -> Self {
        Self {
            poses: 4_000_000,
            bytes: 2 << 30,
        }
    }

    /// 在展开之前调用。
    fn spend(&mut self, count: usize, each: usize) -> Result<()> {
        let left = self.bytes.checked_sub(count.saturating_mul(each));
        self.bytes = left.context("模型展开后过大，请先减面，或拆成几个文件")?;
        Ok(())
    }

    /// 含首尾两端的取样时刻。间隔略作调整，让最后一帧正好落在结尾，循环动画才接得上。
    fn samples(
        &mut self,
        seconds: f64,
        fps: f64,
        nodes: usize,
    ) -> Result<impl Iterator<Item = f64> + use<>> {
        ensure!((0. ..3600.).contains(&seconds), "动画的时长无效");
        let count = (seconds * fps).round().max(1.) as usize;
        let poses = (count + 1).saturating_mul(nodes);
        let left = self.poses.checked_sub(poses);
        self.poses = left.context("动画总长过长，请降低 fps 或拆成几个文件")?;
        Ok((0..=count).map(move |i| seconds * i as f64 / count as f64))
    }
}

impl Scene {
    pub fn open(file: &Path, fps: f64) -> Result<Self> {
        ensure!(
            fps.is_finite() && (1. ..=120.).contains(&fps),
            "帧率需要在 1 到 120 之间"
        );
        let kind = file.extension().and_then(|e| e.to_str()).unwrap_or("");
        let scene = match kind.to_ascii_lowercase().as_str() {
            "glb" | "gltf" => gltf::open(file, fps),
            "fbx" => fbx::open(file, fps),
            "smd" => smd::open(file, fps),
            _ => bail!("支持 .glb、.gltf、.fbx 和 .smd，不支持 {}", file.display()),
        };
        let scene = scene.and_then(|s| s.checked().map(|()| s));
        let mut scene = scene.with_context(|| format!("无法读取 {}", file.display()))?;
        // 动作按动画名引用动画，同名的加上序号
        for i in 1..scene.takes.len() {
            let (before, rest) = scene.takes.split_at_mut(i);
            let base = rest[0].name.clone();
            let mut n = 2;
            while before.iter().any(|t| t.name == rest[0].name) {
                rest[0].name = format!("{base} {n}");
                n += 1;
            }
        }
        Ok(scene)
    }

    fn checked(&self) -> Result<()> {
        for start in 0..self.nodes.len() {
            let mut at = self.nodes[start].parent;
            let mut depth = 0;
            while let Some(parent) = at {
                let node = self.nodes.get(parent).context("父节点不存在")?;
                depth += 1;
                ensure!(depth < self.nodes.len(), "节点层级成环");
                at = node.parent;
            }
        }
        let joints = self.skins.iter().flat_map(|s| &s.joints);
        ensure!(
            joints.map(|j| j.0).all(|n| n < self.nodes.len()),
            "蒙皮引用了不存在的节点"
        );
        Ok(())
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
