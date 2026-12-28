/*
 * [INPUT]: GLB 或带外部文件的 glTF 2.0
 * [OUTPUT]: 含节点、蒙皮、材质贴图与取样动画的 Scene
 * [POS]: glTF 读取层，坐标换算在 model.rs
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Budget, Node, Offsets, Paint, Part, Scene, Skin, Take, beside, upright};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DQuat, DVec3, Mat4, Quat, Vec3};
use gltf::{
    Document,
    animation::{Interpolation, util::ReadOutputs},
    buffer, image,
    material::AlphaMode,
    mesh::{Mode, Semantic},
};
use std::path::Path;

/// 解开 `data:` 地址里的 base64。
fn embedded(uri: &str) -> Option<Result<Vec<u8>>> {
    let (head, body) = uri.strip_prefix("data:")?.split_once(',')?;
    if !head.ends_with(";base64") {
        return None;
    }
    let mut out = Vec::with_capacity(body.len() / 4 * 3);
    let (mut bits, mut held) = (0u32, 0);
    for c in body.bytes().filter(|c| *c != b'=') {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Some(Err(anyhow::anyhow!("内嵌数据不是 base64"))),
        };
        bits = bits << 6 | u32::from(value);
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(Ok(out))
}

/// 还原地址里的 `%XX`。
fn decoded(uri: &str) -> String {
    let mut out = vec![];
    let mut rest = uri.as_bytes();
    while let Some((&first, tail)) = rest.split_first() {
        let hex = tail.get(..2).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(byte) if first == b'%' => {
                out.push(byte);
                rest = &tail[2..];
            }
            _ => {
                out.push(first);
                rest = tail;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn fetch(uri: &str, model: &Path) -> Result<Vec<u8>> {
    if let Some(bytes) = embedded(uri) {
        return bytes;
    }
    let name = decoded(uri);
    let path = beside(model, &name);
    let path = path.with_context(|| format!("模型所在目录里没有它引用的文件 {name}"))?;
    Ok(std::fs::read(path)?)
}

struct Data {
    buffers: Vec<Vec<u8>>,
}

impl Data {
    fn bytes(&self, buffer: buffer::Buffer<'_>) -> Option<&[u8]> {
        self.buffers.get(buffer.index()).map(Vec::as_slice)
    }
    fn image(&self, image: &image::Image<'_>, file: &Path) -> Result<Vec<u8>> {
        match image.source() {
            image::Source::Uri { uri, .. } => fetch(uri, file),
            image::Source::View { view, .. } => {
                let bytes = self.bytes(view.buffer()).context("贴图数据缺失")?;
                let range = view.offset()..view.offset() + view.length();
                Ok(bytes.get(range).context("贴图数据越界")?.to_vec())
            }
        }
    }
}

pub(super) fn open(file: &Path, fps: f64) -> Result<Scene> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice(&std::fs::read(file)?)?;
    let mut blob = blob;
    let mut buffers = vec![];
    let mut budget = Budget::new();
    for b in document.buffers() {
        let bytes = match b.source() {
            buffer::Source::Bin => blob.take().context("GLB 缺少数据块")?,
            buffer::Source::Uri(uri) => fetch(uri, file)?,
        };
        ensure!(bytes.len() >= b.length(), "glTF 数据不完整");
        budget.spend(bytes.len(), 1)?;
        buffers.push(bytes);
    }
    let data = Data { buffers };
    let mut scene = Scene {
        basis: upright(),
        ..Scene::default()
    };
    // 稀疏数据只写长度，不受文件大小限制
    ensure!(
        document.accessors().all(|a| a.count() <= 10_000_000),
        "数据块过长"
    );
    nodes(&document, &mut scene);
    for skin in document.skins() {
        let reader = skin.reader(|b| data.bytes(b));
        let inverse = reader.read_inverse_bind_matrices();
        let mut inverse = inverse.into_iter().flatten();
        let mut joints = vec![];
        for joint in skin.joints() {
            // 规范允许省略，省略时为单位矩阵
            let m = inverse
                .next()
                .map_or(Mat4::IDENTITY, |m| Mat4::from_cols_array_2d(&m));
            joints.push((joint.index(), m.as_dmat4()));
        }
        scene.skins.push(Skin { joints });
    }
    for material in document.materials() {
        let paint = paint(&material, &data, file)?;
        budget.spend(paint.image.as_ref().map_or(0, Vec::len), 1)?;
        scene.paints.push(paint);
    }
    for mesh in document.nodes().filter_map(|n| n.mesh()) {
        // 每个网格各存一份形变名称
        let names = mesh.extras().as_ref().map_or(0, |raw| raw.get().len());
        for primitive in mesh.primitives() {
            budget.spend(names, 1)?;
            spread(&primitive, &mut budget)?;
        }
    }
    for node in document.nodes() {
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                if let Some(part) = part(&node, &mesh, &primitive, &data, &mut scene.paints)? {
                    scene.parts.push(part);
                }
            }
        }
    }
    for animation in document.animations() {
        scene
            .takes
            .push(take(&animation, &data, &scene.nodes, fps, &mut budget)?);
    }
    Ok(scene)
}

fn nodes(document: &Document, scene: &mut Scene) {
    for node in document.nodes() {
        let name = node.name().map(str::to_owned);
        scene.nodes.push(Node {
            name: name.unwrap_or_else(|| format!("node_{}", node.index())),
            parent: None,
            local: Mat4::from_cols_array_2d(&node.transform().matrix()).as_dmat4(),
        });
    }
    for node in document.nodes() {
        for child in node.children() {
            scene.nodes[child.index()].parent = Some(node.index());
        }
    }
}

fn paint(material: &gltf::Material<'_>, data: &Data, file: &Path) -> Result<Paint> {
    let pbr = material.pbr_metallic_roughness();
    let texture = pbr.base_color_texture();
    let image = texture.map(|t| data.image(&t.texture().source(), file));
    let name = material.name().map(str::to_owned);
    Ok(Paint {
        name: name.unwrap_or_else(|| format!("material_{}", material.index().unwrap_or(0))),
        image: image.transpose()?,
        color: pbr.base_color_factor(),
        cutout: material.alpha_mode() != AlphaMode::Opaque,
        lost: None,
    })
}

/// 一个网格读进来占多少内存。
fn spread(primitive: &gltf::Primitive<'_>, budget: &mut Budget) -> Result<()> {
    let count = primitive.get(&Semantic::Positions).map_or(0, |a| a.count());
    let sets = primitive
        .attributes()
        .filter(|(s, _)| matches!(s, Semantic::Joints(_)));
    // 位置、法线、贴图坐标和权重表，每组骨骼四个权重，每个形变再加一份位置和法线
    let each = 80 + 64 * sets.count() + 48 * primitive.morph_targets().count();
    budget.spend(count, each)?;
    budget.spend(primitive.indices().map_or(count, |a| a.count()), 16)
}

fn part(
    node: &gltf::Node<'_>,
    mesh: &gltf::Mesh<'_>,
    primitive: &gltf::Primitive<'_>,
    data: &Data,
    paints: &mut Vec<Paint>,
) -> Result<Option<Part>> {
    // 点和线没有三角面
    if matches!(
        primitive.mode(),
        Mode::Points | Mode::Lines | Mode::LineLoop | Mode::LineStrip
    ) {
        return Ok(None);
    }
    let name = mesh.name().unwrap_or("网格");
    let reader = primitive.reader(|b| data.bytes(b));
    let vectors = |v: [f32; 3]| Vec3::from(v).as_dvec3();
    let positions: Vec<_> = reader
        .read_positions()
        .with_context(|| format!("{name} 没有顶点，或使用了不支持的压缩"))?
        .map(vectors)
        .collect();
    let count = positions.len();
    let index: Vec<u32> = match reader.read_indices() {
        Some(indices) => indices.into_u32().collect(),
        None => (0..u32::try_from(count)?).collect(),
    };
    ensure!(
        index.iter().all(|&i| (i as usize) < count),
        "{name} 的三角面指向不存在的顶点"
    );
    let faces: Vec<[u32; 3]> = match primitive.mode() {
        Mode::TriangleStrip => index
            .windows(3)
            .enumerate()
            .map(|(i, w)| {
                if i % 2 == 0 {
                    [w[0], w[1], w[2]]
                } else {
                    [w[1], w[0], w[2]]
                }
            })
            .collect(),
        Mode::TriangleFan => index
            .windows(2)
            .skip(1)
            .map(|w| [index[0], w[0], w[1]])
            .collect(),
        _ => index.as_chunks::<3>().0.to_vec(),
    };
    // 各项数据的长度写在文件里，可能对不上
    let same = |found: usize| -> Result<()> {
        ensure!(found == count, "{name} 的顶点数据长度不一致");
        Ok(())
    };
    let normals: Vec<DVec3> = match reader.read_normals() {
        Some(normals) => normals.map(vectors).collect(),
        None => smooth(&positions, &faces),
    };
    let uv: Vec<[f32; 2]> = match reader.read_tex_coords(0) {
        Some(uv) => uv.into_f32().collect(),
        None => vec![[0.; 2]; count],
    };
    same(normals.len())?;
    same(uv.len())?;
    let mut weights: Vec<Vec<(usize, f64)>> = vec![vec![]; count];
    let skin = node.skin().map(|s| s.index());
    // 每组四个，有的文件用第二组存放第五根以后的骨骼
    for set in 0.. {
        let (Some(joints), Some(values)) = (reader.read_joints(set), reader.read_weights(set))
        else {
            break;
        };
        for ((links, joints), values) in weights
            .iter_mut()
            .zip(joints.into_u16())
            .zip(values.into_f32())
        {
            for (joint, value) in joints.into_iter().zip(values) {
                if value > 0. {
                    links.push((usize::from(joint), f64::from(value)));
                }
            }
        }
    }
    let labels: Vec<String> = mesh
        .extras()
        .as_ref()
        .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw.get()).ok())
        .and_then(|v| serde_json::from_value(v["targetNames"].clone()).ok())
        .unwrap_or_default();
    let mut shapes = vec![];
    for (i, (offsets, turns, _)) in reader.read_morph_targets().enumerate() {
        let list = |v: Option<gltf::accessor::Iter<'_, [f32; 3]>>| -> Result<Vec<DVec3>> {
            let Some(v) = v else {
                return Ok(vec![DVec3::ZERO; count]);
            };
            let v: Vec<_> = v.map(vectors).collect();
            same(v.len())?;
            Ok(v)
        };
        shapes.push(Offsets {
            name: labels
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("shape_{i}")),
            positions: list(offsets)?,
            normals: list(turns)?,
        });
    }
    let paint = primitive.material().index().unwrap_or_else(|| {
        // 没有材质的网格共用一个灰色材质
        let plain = paints.iter().position(|p| p.name == "plain");
        plain.unwrap_or_else(|| {
            paints.push(Paint {
                name: "plain".into(),
                image: None,
                color: [0.8, 0.8, 0.8, 1.],
                cutout: false,
                lost: None,
            });
            paints.len() - 1
        })
    });
    Ok(Some(Part {
        node: node.index(),
        skin,
        paint,
        positions,
        normals,
        uv,
        weights,
        faces,
        shapes,
    }))
}

/// 文件没有法线时，按面积加权取相邻三角面的平均。
pub(super) fn smooth(positions: &[DVec3], faces: &[[u32; 3]]) -> Vec<DVec3> {
    let mut out = vec![DVec3::ZERO; positions.len()];
    for face in faces {
        let [a, b, c] = face.map(|i| positions[i as usize]);
        let normal = (b - a).cross(c - a);
        for i in face {
            out[*i as usize] += normal;
        }
    }
    out.into_iter().map(|n| n.normalize_or(DVec3::Y)).collect()
}

/// 取样点左侧的关键帧和两帧之间的比例。
fn bracket(times: &[f32], at: f64) -> (usize, f64) {
    let next = times.partition_point(|&t| f64::from(t) <= at);
    if next == 0 {
        return (0, 0.);
    }
    if next == times.len() {
        return (times.len() - 1, 0.);
    }
    let (a, b) = (f64::from(times[next - 1]), f64::from(times[next]));
    (next - 1, (at - a) / (b - a))
}

/// 三次样条的四个系数，依次乘前值、前出切线、后值、后入切线。
fn spline(t: f64, span: f64) -> [f64; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        2. * t3 - 3. * t2 + 1.,
        span * (t3 - 2. * t2 + t),
        -2. * t3 + 3. * t2,
        span * (t3 - t2),
    ]
}

struct Curve<T> {
    node: usize,
    times: Vec<f32>,
    values: Vec<T>,
    mode: Interpolation,
}

impl<T: Copy> Curve<T> {
    fn at(
        &self,
        time: f64,
        lerp: impl Fn(T, T, f64) -> T,
        blend: impl Fn([T; 4], [f64; 4]) -> T,
    ) -> T {
        let (i, t) = bracket(&self.times, time);
        match self.mode {
            // 样条的每个关键帧存三个值：入切线、值、出切线
            Interpolation::CubicSpline if t > 0. => {
                let v = |k: usize, part: usize| self.values[k * 3 + part];
                let span = f64::from(self.times[i + 1]) - f64::from(self.times[i]);
                blend(
                    [v(i, 1), v(i, 2), v(i + 1, 1), v(i + 1, 0)],
                    spline(t, span),
                )
            }
            Interpolation::CubicSpline => self.values[i * 3 + 1],
            Interpolation::Linear if t > 0. => lerp(self.values[i], self.values[i + 1], t),
            _ => self.values[i],
        }
    }
}

fn take(
    animation: &gltf::Animation<'_>,
    data: &Data,
    nodes: &[Node],
    fps: f64,
    budget: &mut Budget,
) -> Result<Take> {
    let mut moves = vec![];
    let mut turns = vec![];
    let mut scales = vec![];
    let mut end = 0f32;
    // 取样之后就释放，每段动画单独计算
    let mut keys = Budget::new();
    for channel in animation.channels() {
        keys.spend(channel.sampler().input().count(), 4)?;
        keys.spend(channel.sampler().output().count(), 32)?;
    }
    for channel in animation.channels() {
        let node = channel.target().node().index();
        let reader = channel.reader(|b| data.bytes(b));
        let times: Vec<f32> = reader.read_inputs().context("动画缺少时间")?.collect();
        let mode = channel.sampler().interpolation();
        let Some(&last) = times.last() else { continue };
        ensure!(
            times.is_sorted() && last.is_finite() && last < 3600.,
            "动画的时间无效"
        );
        end = end.max(last);
        let size = times.len()
            * if mode == Interpolation::CubicSpline {
                3
            } else {
                1
            };
        let vectors = |v: Vec<[f32; 3]>| -> Result<Vec<DVec3>> {
            ensure!(v.len() >= size, "动画缺少数值");
            Ok(v.into_iter().map(|v| Vec3::from(v).as_dvec3()).collect())
        };
        match reader.read_outputs().context("动画缺少数值")? {
            ReadOutputs::Translations(v) => moves.push(Curve {
                node,
                times,
                values: vectors(v.collect())?,
                mode,
            }),
            ReadOutputs::Scales(v) => scales.push(Curve {
                node,
                times,
                values: vectors(v.collect())?,
                mode,
            }),
            ReadOutputs::Rotations(v) => {
                let values: Vec<_> = v
                    .into_f32()
                    .map(|q| Quat::from_array(q).as_dquat())
                    .collect();
                ensure!(values.len() >= size, "动画缺少数值");
                turns.push(Curve {
                    node,
                    times,
                    values,
                    mode,
                });
            }
            // 表情权重不属于骨骼动作
            ReadOutputs::MorphTargetWeights(_) => {}
        }
    }
    let rest: Vec<_> = nodes
        .iter()
        .map(|n| n.local.to_scale_rotation_translation())
        .collect();
    let name = animation.name().map(str::to_owned);
    let name = name.unwrap_or_else(|| format!("clip_{}", animation.index()));
    if moves.is_empty() && turns.is_empty() && scales.is_empty() {
        bail!("动画 {name} 没有节点的动作");
    }
    let mix = |a: DVec3, b: DVec3, t: f64| a.lerp(b, t);
    let sum = |v: [DVec3; 4], k: [f64; 4]| v.iter().zip(k).map(|(v, k)| *v * k).sum();
    let seconds = f64::from(end);
    let poses = budget
        .samples(seconds, fps, nodes.len())?
        .map(|time| {
            let mut pose = rest.clone();
            for c in &moves {
                pose[c.node].2 = c.at(time, mix, sum);
            }
            for c in &scales {
                pose[c.node].0 = c.at(time, mix, sum);
            }
            for c in &turns {
                pose[c.node].1 = c.at(
                    time,
                    |a, b, t| a.slerp(b, t),
                    |v, k| {
                        let sum = v.iter().zip(k).map(|(q, k)| *q * k);
                        sum.fold(DQuat::from_xyzw(0., 0., 0., 0.), |a, b| a + b)
                    },
                );
            }
            pose.into_iter()
                .map(|(s, r, t)| DMat4::from_scale_rotation_translation(s, r.normalize(), t))
                .collect()
        })
        .collect();
    Ok(Take {
        name,
        seconds,
        poses,
    })
}
