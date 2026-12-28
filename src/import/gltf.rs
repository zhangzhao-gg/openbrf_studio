/*
 * [INPUT]: GLB 或带外部文件的 glTF 2.0，可以带材质、贴图和整数顶点的扩展
 * [OUTPUT]: 含节点、蒙皮、材质贴图与取样动画的 Scene，读不了的压缩格式说明怎样解决
 * [POS]: glTF 读取层，坐标换算在 model.rs
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    Budget, Lost, Node, Offsets, Paint, Part, Scene, Skin, Take,
    accessor::{Data, read},
    beside, upright,
};
use anyhow::{Context, Result, bail, ensure};
use glam::{DMat4, DQuat, DVec3, Mat4};
use gltf::{
    Accessor, Document,
    animation::{Interpolation, Property},
    buffer, image,
    material::AlphaMode,
    mesh::{Mode, Semantic},
    texture,
};
use std::path::Path;

/// 读不了的压缩：扩展名、压缩的叫法，和从哪个版本起的 Blender 能打开它。
const PACKED: [(&str, &str, &str); 4] = [
    ("KHR_draco_mesh_compression", "Draco", ""),
    ("EXT_meshopt_compression", "meshopt", "5.2"),
    ("KHR_meshopt_compression", "meshopt", "5.2"),
    ("KHR_texture_basisu", "Basis Universal", "5.3"),
];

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

fn picture(image: &image::Image<'_>, data: &Data, file: &Path) -> Result<Vec<u8>> {
    match image.source() {
        image::Source::Uri { uri, .. } => fetch(uri, file),
        image::Source::View { view, .. } => Ok(data.view(&view)?.to_vec()),
    }
}

/// 文件用到的压缩和解决办法，没有用到时为空。
fn packed(names: &[String]) -> Option<String> {
    let used = PACKED.iter().filter(|p| names.iter().any(|n| n == p.0));
    let mut kinds: Vec<_> = used.clone().map(|p| p.1).collect();
    kinds.dedup();
    let kinds = kinds.join("、");
    Some(match used.map(|p| p.2).max()? {
        "" => format!(
            "模型用了 {kinds} 压缩，这里读不了。请在 Blender 里打开它，重新导出 GLB，不要勾选压缩"
        ),
        version => format!(
            "模型用了 {kinds} 压缩，这里读不了。请在 Blender {version} 或更新的版本里打开它，重新导出 GLB，不要勾选压缩"
        ),
    })
}

/// 解析并检查 JSON。
fn parse(bytes: &[u8]) -> Result<(Document, Option<Vec<u8>>)> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice_without_validation(bytes)?;
    let mut json = document.into_json();
    if let Some(reason) = packed(&json.extensions_required) {
        bail!(reason);
    }
    // 整数顶点由 accessor.rs 换算，其余材质扩展只影响光照
    let known = gltf::json::extensions::ENABLED_EXTENSIONS;
    json.extensions_required.retain(|name| {
        let harmless = name == "KHR_mesh_quantization" || name.starts_with("KHR_materials_");
        !harmless && !known.contains(&name.as_str())
    });
    ensure!(
        json.extensions_required.is_empty(),
        "文件要求支持扩展 {}，这里读不了。请在 Blender 里打开它，重新导出 GLB",
        json.extensions_required.join("、")
    );
    // 有的文件用了压缩却没有写成必需，这时会缺少数据
    let reason = packed(&json.extensions_used);
    match (Document::from_json(json), reason) {
        (Err(_), Some(reason)) => bail!(reason),
        (document, _) => Ok((document?, blob)),
    }
}

pub(super) fn open(file: &Path, fps: f64) -> Result<Scene> {
    let (document, mut blob) = parse(&std::fs::read(file)?)?;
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
        // 规范允许省略，省略时为单位矩阵
        let inverse = match skin.inverse_bind_matrices() {
            Some(matrices) => {
                budget.spend(matrices.count(), size_of::<DMat4>())?;
                read::<16>(&matrices, &data)?
            }
            None => vec![],
        };
        let mut inverse = inverse.iter().map(DMat4::from_cols_array);
        let mut joints = vec![];
        for joint in skin.joints() {
            joints.push((joint.index(), inverse.next().unwrap_or_default()));
        }
        scene.skins.push(Skin { joints });
    }
    for material in document.materials() {
        let paint = paint(&material, &document, &data, file)?;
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
        match take(&animation, &data, &scene.nodes, fps, &mut budget)? {
            Some(take) => scene.takes.push(take),
            None => scene.morphs.push(title(&animation)),
        }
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

/// 底色贴图和底色系数。Sketchfab 等导出的旧式材质写在扩展里，规范要求以扩展为准。
fn base<'a>(material: &gltf::Material<'a>) -> (Option<texture::Info<'a>>, [f32; 4]) {
    if let Some(old) = material.pbr_specular_glossiness() {
        return (old.diffuse_texture(), old.diffuse_factor());
    }
    let pbr = material.pbr_metallic_roughness();
    (pbr.base_color_texture(), pbr.base_color_factor())
}

fn paint(
    material: &gltf::Material<'_>,
    document: &Document,
    data: &Data,
    file: &Path,
) -> Result<Paint> {
    let (texture, color) = base(material);
    let mut paint = Paint {
        name: material.name().map_or_else(
            || format!("material_{}", material.index().unwrap_or(0)),
            str::to_owned,
        ),
        image: None,
        color,
        cutout: material.alpha_mode() != AlphaMode::Opaque,
        lost: None,
    };
    if let Some(texture) = texture.map(|t| t.texture()) {
        // WebP 写在扩展里，同时带有 PNG 或 JPEG 时用后者
        let webp = || {
            let source = texture.extension_value("EXT_texture_webp")?["source"].as_u64()?;
            document.images().nth(usize::try_from(source).ok()?)
        };
        match texture.source().or_else(webp) {
            Some(image) => paint.image = Some(picture(&image, data, file)?),
            None => {
                let kind = texture.extensions().and_then(|e| e.keys().next());
                paint.lost = Some(Lost::Kind(kind.map_or("?", String::as_str).into()));
            }
        }
    }
    Ok(paint)
}

fn vectors(rows: Vec<[f64; 3]>) -> Vec<DVec3> {
    rows.into_iter().map(DVec3::from_array).collect()
}

/// 网格的名称和顶点数。
#[derive(Clone, Copy)]
struct Shape<'a> {
    name: &'a str,
    count: usize,
}

impl Shape<'_> {
    /// 每个顶点一行的数据。长度写在文件里，可能对不上，展开之前核对。
    fn read<const N: usize>(self, accessor: &Accessor<'_>, data: &Data) -> Result<Vec<[f64; N]>> {
        ensure!(
            accessor.count() == self.count,
            "{} 的顶点数据长度不一致",
            self.name
        );
        read(accessor, data)
    }
}

/// 底色贴图的坐标。KHR_texture_transform 先缩放，再绕左上角逆时针转动，最后平移。
fn coordinates(
    primitive: &gltf::Primitive<'_>,
    data: &Data,
    shape: Shape<'_>,
) -> Result<Vec<[f32; 2]>> {
    let (texture, _) = base(&primitive.material());
    let change = texture.as_ref().and_then(|t| t.texture_transform());
    let set = change.as_ref().and_then(|c| c.tex_coord());
    let set = set.or_else(|| Some(texture.as_ref()?.tex_coord()));
    let Some(uv) = primitive.get(&Semantic::TexCoords(set.unwrap_or(0))) else {
        return Ok(vec![[0.; 2]; shape.count]);
    };
    let uv = shape.read::<2>(&uv, data)?.into_iter();
    let Some(change) = change else {
        return Ok(uv.map(|p| p.map(|v| v as f32)).collect());
    };
    let [offset, scale] = [change.offset(), change.scale()].map(|v| v.map(f64::from));
    let (sin, cos) = f64::from(change.rotation()).sin_cos();
    let moved = uv.map(|[u, v]| {
        let (u, v) = (u * scale[0], v * scale[1]);
        // V 轴向下，逆时针的符号与通常的写法相反
        [
            (cos * u + sin * v + offset[0]) as f32,
            (cos * v - sin * u + offset[1]) as f32,
        ]
    });
    Ok(moved.collect())
}

/// 一个网格读进来占多少内存。
fn spread(primitive: &gltf::Primitive<'_>, budget: &mut Budget) -> Result<()> {
    let count = primitive.get(&Semantic::Positions).map_or(0, |a| a.count());
    let sets = primitive
        .attributes()
        .filter(|(s, _)| matches!(s, Semantic::Joints(_)));
    // 位置、法线、贴图坐标、权重表和读取时的一份临时数值，每组骨骼四个权重，每个形变再加一份位置和法线
    let each = 144 + 64 * sets.count() + 48 * primitive.morph_targets().count();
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
    let positions = primitive.get(&Semantic::Positions);
    let positions = positions.with_context(|| format!("{name} 没有顶点"))?;
    let positions = vectors(read(&positions, data)?);
    let count = positions.len();
    let shape = Shape { name, count };
    let index: Vec<u32> = match primitive.indices() {
        Some(indices) => {
            let indices = read::<1>(&indices, data)?;
            indices.into_iter().map(|[i]| i as u32).collect()
        }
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
    let normals = match primitive.get(&Semantic::Normals) {
        Some(normals) => vectors(shape.read(&normals, data)?),
        None => smooth(&positions, &faces),
    };
    let uv = coordinates(primitive, data, shape)?;
    let mut weights: Vec<Vec<(usize, f64)>> = vec![vec![]; count];
    let skin = node.skin().map(|s| s.index());
    // 每组四个，有的文件用第二组存放第五根以后的骨骼
    for set in 0.. {
        let (Some(joints), Some(values)) = (
            primitive.get(&Semantic::Joints(set)),
            primitive.get(&Semantic::Weights(set)),
        ) else {
            break;
        };
        let joints = shape.read::<4>(&joints, data)?;
        let values = shape.read::<4>(&values, data)?;
        for ((links, joints), values) in weights.iter_mut().zip(joints).zip(values) {
            for (joint, value) in joints.into_iter().zip(values) {
                if value > 0. {
                    links.push((joint as usize, value));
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
    for (i, target) in primitive.morph_targets().enumerate() {
        let list = |moves: Option<Accessor<'_>>| -> Result<Vec<DVec3>> {
            Ok(match moves {
                Some(moves) => vectors(shape.read(&moves, data)?),
                None => vec![DVec3::ZERO; count],
            })
        };
        shapes.push(Offsets {
            name: labels
                .get(i)
                .cloned()
                .unwrap_or_else(|| format!("shape_{i}")),
            positions: list(target.positions())?,
            normals: list(target.normals())?,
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
fn bracket(times: &[f64], at: f64) -> (usize, f64) {
    let next = times.partition_point(|&t| t <= at);
    if next == 0 {
        return (0, 0.);
    }
    if next == times.len() {
        return (times.len() - 1, 0.);
    }
    let (a, b) = (times[next - 1], times[next]);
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
    times: Vec<f64>,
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
                let span = self.times[i + 1] - self.times[i];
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

fn title(animation: &gltf::Animation<'_>) -> String {
    let name = animation.name().map(str::to_owned);
    name.unwrap_or_else(|| format!("clip_{}", animation.index()))
}

/// 一段动画。只有表情权重、没有带动任何节点时为空。
fn take(
    animation: &gltf::Animation<'_>,
    data: &Data,
    nodes: &[Node],
    fps: f64,
    budget: &mut Budget,
) -> Result<Option<Take>> {
    let mut moves = vec![];
    let mut turns = vec![];
    let mut scales = vec![];
    let mut seconds = 0f64;
    // 取样之后就释放，每段动画单独计算
    let mut keys = Budget::new();
    for channel in animation.channels() {
        keys.spend(channel.sampler().input().count(), 16)?;
        keys.spend(channel.sampler().output().count(), 64)?;
    }
    for channel in animation.channels() {
        let node = channel.target().node().index();
        let (sampler, property) = (channel.sampler(), channel.target().property());
        let times = read::<1>(&sampler.input(), data)?;
        let times: Vec<f64> = times.into_iter().map(|[t]| t).collect();
        let mode = sampler.interpolation();
        let Some(&last) = times.last() else { continue };
        ensure!(
            times.is_sorted() && last.is_finite() && last < 3600.,
            "动画的时间无效"
        );
        seconds = seconds.max(last);
        // 表情权重不属于骨骼动作
        if property == Property::MorphTargetWeights {
            continue;
        }
        let cubic = mode == Interpolation::CubicSpline;
        let size = times.len() * if cubic { 3 } else { 1 };
        let output = sampler.output();
        ensure!(output.count() >= size, "动画缺少数值");
        if property == Property::Rotation {
            let values = read::<4>(&output, data)?;
            turns.push(Curve {
                node,
                times,
                values: values.into_iter().map(DQuat::from_array).collect(),
                mode,
            });
            continue;
        }
        let curve = Curve {
            node,
            times,
            values: vectors(read(&output, data)?),
            mode,
        };
        match property {
            Property::Scale => scales.push(curve),
            _ => moves.push(curve),
        }
    }
    let rest: Vec<_> = nodes
        .iter()
        .map(|n| n.local.to_scale_rotation_translation())
        .collect();
    if moves.is_empty() && turns.is_empty() && scales.is_empty() {
        return Ok(None);
    }
    let mix = |a: DVec3, b: DVec3, t: f64| a.lerp(b, t);
    let sum = |v: [DVec3; 4], k: [f64; 4]| v.iter().zip(k).map(|(v, k)| *v * k).sum();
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
    Ok(Some(Take {
        name: title(animation),
        seconds,
        poses,
    }))
}
