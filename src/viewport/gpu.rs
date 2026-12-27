/*
 * [INPUT]: wgpu 设备、Scene、Camera 与显示模式
 * [OUTPUT]: 写入目标贴图的一帧，按内容复用的几何与贴图
 * [POS]: 桌面视口和出图共用的绘制层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    Camera, Scene,
    marks::Stroke,
    rig::BONES,
    scene::{Look, Piece},
};
use crate::{Geometry, dds};
use dds::Texels;
use glam::{Mat4, Vec2, Vec3};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Mode {
    #[default]
    Map,
    Clay,
    Wire,
}

const SAMPLES: u32 = 4;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Style {
    blend: u8,
    write: bool,
    test: bool,
    mirrored: bool,
    wire: bool,
}

struct Buffers {
    source: Weak<Geometry>,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

struct Image {
    source: Weak<dds::Texture>,
    view: wgpu::TextureView,
    green: bool,
}

struct Target {
    size: (u32, u32),
    color: wgpu::TextureView,
    depth: wgpu::TextureView,
}

/// 一帧要画的内容。两个场景左右并排，共用镜头。
pub struct View<'a> {
    pub scenes: &'a [&'a Scene],
    pub camera: Camera,
    pub mode: Mode,
    pub grid: bool,
    pub axes: bool,
    /// 预乘 alpha 的背景色。
    pub background: [f64; 4],
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    format: wgpu::TextureFormat,
    shader: wgpu::ShaderModule,
    layout: wgpu::PipelineLayout,
    draw_layout: wgpu::BindGroupLayout,
    uniform_layout: wgpu::BindGroupLayout,
    pose_layout: wgpu::BindGroupLayout,
    lines: wgpu::RenderPipeline,
    marks: wgpu::RenderPipeline,
    grid: (wgpu::Buffer, u32),
    axes: (wgpu::Buffer, u32),
    sampler: wgpu::Sampler,
    blank: wgpu::TextureView,
    pipelines: HashMap<Style, wgpu::RenderPipeline>,
    buffers: HashMap<usize, Buffers>,
    images: HashMap<PathBuf, Image>,
    target: Option<Target>,
}

fn bytes(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

fn matrix(m: Mat4) -> [f32; 16] {
    m.to_cols_array()
}

const STRIDE: usize = 76;

fn interleave(g: &Geometry) -> Vec<u8> {
    let n = g.positions.len() / 3;
    let mut out = Vec::with_capacity(n * STRIDE);
    let floats = |out: &mut Vec<u8>, v: &[f32]| {
        for x in v {
            out.extend(x.to_le_bytes());
        }
    };
    for i in 0..n {
        floats(&mut out, &g.positions[i * 3..i * 3 + 3]);
        floats(&mut out, &g.normals[i * 3..i * 3 + 3]);
        floats(&mut out, &g.uv[i * 2..i * 2 + 2]);
        out.extend(&g.colors[i * 3..i * 3 + 3]);
        out.push(255);
        floats(&mut out, &g.tangents[i * 4..i * 4 + 4]);
        if g.joints.is_empty() {
            out.extend([0; 24]);
        } else {
            for j in &g.joints[i * 4..i * 4 + 4] {
                out.extend(j.to_le_bytes());
            }
            floats(&mut out, &g.weights[i * 4..i * 4 + 4]);
        }
    }
    out
}

// 没有自带 mip 的贴图逐级取四个像素的平均。
fn shrink(pixels: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
    let at = |x: u32, y: u32, c: usize| {
        u32::from(pixels[((y.min(h - 1) * w + x.min(w - 1)) * 4) as usize + c])
    };
    let mut out = Vec::with_capacity((nw * nh * 4) as usize);
    for y in 0..nh {
        for x in 0..nw {
            for c in 0..4 {
                let sum = at(2 * x, 2 * y, c)
                    + at(2 * x + 1, 2 * y, c)
                    + at(2 * x, 2 * y + 1, c)
                    + at(2 * x + 1, 2 * y + 1, c);
                out.push(((sum + 2) / 4) as u8);
            }
        }
    }
    (out, nw, nh)
}

// 均值落在 (0, 0.5, 0, 0.5) 附近的贴图是只存斜率的法线。
fn slopes(t: &dds::Texture) -> bool {
    let (w, h) = (t.width, t.height);
    let level = (0..t.levels)
        .find(|l| (w >> l).max(h >> l) <= 64)
        .unwrap_or(t.levels - 1);
    let size = |l: u32| ((w >> l).max(1) as usize, (h >> l).max(1) as usize);
    let decoded;
    let pixels = match t.texels {
        Texels::Rgba => &t.bytes,
        Texels::Block(f) => {
            let start: usize = (0..level)
                .map(|l| f.compressed_size(size(l).0, size(l).1))
                .sum();
            let (w, h) = size(level);
            let mut out = vec![0; w * h * 4];
            f.decompress(&t.bytes[start..], w, h, &mut out);
            decoded = out;
            &decoded
        }
    };
    let step = (pixels.len() / 4 / 1024).max(1);
    let mut sum = [0u64; 4];
    let mut count = 0;
    for p in pixels.as_chunks::<4>().0.iter().step_by(step) {
        for (s, v) in sum.iter_mut().zip(p) {
            *s += u64::from(*v);
        }
        count += 1;
    }
    let [r, g, b, a] = sum.map(|s| s as f32 / count as f32 / 255.);
    r <= 0.1 && b <= 0.1 && (g - 0.5).abs() <= 0.1 && (a - 0.5).abs() <= 0.1
}

/// 线条换算成屏幕上的三角形，在任何距离都保持同样的粗细。
fn marks(strokes: &[Stroke], camera: &Camera) -> Vec<f32> {
    const ROUND: usize = 14;
    let wide = Vec2::new(camera.aspect, 1.);
    // 视口高度是 2，按 800 像素换算
    let place = |p: Vec3| Some((camera.project(p)? * 2. - Vec2::ONE) * Vec2::new(1., -1.) * wide);
    let mut out = vec![];
    for stroke in strokes {
        let (Some(from), Some(to)) = (place(stroke.from), place(stroke.to)) else {
            continue;
        };
        let half = stroke.width / 800.;
        let mut corner = |p: Vec2| {
            let p = p / wide;
            out.extend([p.x, p.y, 0.]);
            out.extend(stroke.color);
        };
        if stroke.from == stroke.to {
            let rim = |i: usize| {
                let turn = i as f32 / ROUND as f32 * std::f32::consts::TAU;
                from + Vec2::from_angle(turn) * half
            };
            for i in 0..ROUND {
                [rim(i), rim(i + 1), from].into_iter().for_each(&mut corner);
            }
            continue;
        }
        let side = (to - from).normalize_or(Vec2::X).perp() * half;
        let [a, b, c, d] = [from + side, from - side, to - side, to + side];
        [a, b, c, a, c, d].into_iter().for_each(&mut corner);
    }
    out
}

fn uniform(stages: wgpu::ShaderStages) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: stages,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

fn grid_lines() -> Vec<f32> {
    let mut out = vec![];
    for i in 0..=40 {
        let k = i as f32 * 0.5 - 10.;
        let c = if i == 20 {
            [0xb4, 0xca, 0xe0]
        } else {
            [0x89, 0x9e, 0xb8]
        };
        let [r, g, b] = c.map(|v: u8| f32::from(v) / 255.);
        for p in [[-10., k], [10., k], [k, -10.], [k, 10.]] {
            out.extend([p[0], 0., p[1], r, g, b, 0.23]);
        }
    }
    out
}

impl Renderer {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let both = wgpu::ShaderStages::VERTEX_FRAGMENT;
        let layout = |label, entries: &[_]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let uniform_layout = layout("frame", &[uniform(both)]);
        let pose_layout = layout("pose", &[uniform(wgpu::ShaderStages::VERTEX)]);
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let draw_layout = layout(
            "draw",
            &[
                uniform(both),
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                texture(2),
                texture(3),
                texture(4),
            ],
        );
        let pipeline_layout = |label, groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let meshes = pipeline_layout(
            "mesh",
            &[
                Some(&uniform_layout),
                Some(&pose_layout),
                Some(&draw_layout),
            ],
        );
        let line_layout = pipeline_layout("line", &[Some(&uniform_layout)]);
        // 网格线、坐标轴，以及画在模型上面的骨骼和受击范围
        let line = |entry, topology, test| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("line"),
                layout: Some(&line_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: 28,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("line_fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: Some(depth(false, test)),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            })
        };
        let lines = line("line_vertex", wgpu::PrimitiveTopology::LineList, true);
        let marks = line("mark_vertex", wgpu::PrimitiveTopology::TriangleList, false);
        let buffer = |values: Vec<f32>| {
            let count = values.len() as u32 / 7;
            let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("line"),
                contents: &bytes(values),
                usage: wgpu::BufferUsages::VERTEX,
            });
            (buffer, count)
        };
        let axes = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]]
            .into_iter()
            .flat_map(|[x, y, z]| {
                [
                    0.,
                    0.,
                    0.,
                    x,
                    y,
                    z,
                    1.,
                    x * 0.5,
                    y * 0.5,
                    z * 0.5,
                    x,
                    y,
                    z,
                    1.,
                ]
            })
            .collect();
        let blank = device
            .create_texture_with_data(
                queue,
                &wgpu::TextureDescriptor {
                    label: Some("blank"),
                    size: Default::default(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &[255; 4],
            )
            .create_view(&Default::default());
        Self {
            sampler: device.create_sampler(&wgpu::SamplerDescriptor {
                address_mode_u: wgpu::AddressMode::Repeat,
                address_mode_v: wgpu::AddressMode::Repeat,
                mag_filter: wgpu::FilterMode::Linear,
                min_filter: wgpu::FilterMode::Linear,
                mipmap_filter: wgpu::MipmapFilterMode::Linear,
                ..Default::default()
            }),
            grid: buffer(grid_lines()),
            axes: buffer(axes),
            layout: meshes,
            device: device.clone(),
            queue: queue.clone(),
            format,
            shader,
            draw_layout,
            uniform_layout,
            pose_layout,
            lines,
            marks,
            blank,
            pipelines: HashMap::new(),
            buffers: HashMap::new(),
            images: HashMap::new(),
            target: None,
        }
    }

    fn pipeline(&mut self, style: Style) {
        if self.pipelines.contains_key(&style) {
            return;
        }
        use wgpu::BlendFactor::{One, OneMinusSrcAlpha, Src, SrcAlpha, Zero};
        let over = |src, dst| wgpu::BlendComponent {
            src_factor: src,
            dst_factor: dst,
            operation: wgpu::BlendOperation::Add,
        };
        // 颜色遵循 BRF 标志，alpha 按覆盖度累积，供窗口合成使用。
        let blend = match style.blend {
            1 => Some((
                over(SrcAlpha, OneMinusSrcAlpha),
                over(One, OneMinusSrcAlpha),
            )),
            2 => Some((over(SrcAlpha, One), over(Zero, One))),
            3 => Some((over(Zero, Src), over(Zero, One))),
            4 => Some((over(One, One), over(Zero, One))),
            _ => None,
        }
        .map(|(color, alpha)| wgpu::BlendState { color, alpha });
        let pipeline = self
            .device
            .create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("mesh"),
                layout: Some(&self.layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vertex"),
                    compilation_options: Default::default(),
                    buffers: &[Some(wgpu::VertexBufferLayout {
                        array_stride: STRIDE as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &wgpu::vertex_attr_array![
                            0 => Float32x3, 1 => Float32x3, 2 => Float32x2, 3 => Unorm8x4,
                            4 => Float32x4, 5 => Uint16x4, 6 => Float32x4
                        ],
                    })],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some("fragment"),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    front_face: if style.mirrored {
                        wgpu::FrontFace::Cw
                    } else {
                        wgpu::FrontFace::Ccw
                    },
                    // 线框显示全部边，包括背面
                    cull_mode: (!style.wire).then_some(wgpu::Face::Back),
                    // 不支持线框的设备退回实心显示
                    polygon_mode: if style.wire
                        && self
                            .device
                            .features()
                            .contains(wgpu::Features::POLYGON_MODE_LINE)
                    {
                        wgpu::PolygonMode::Line
                    } else {
                        wgpu::PolygonMode::Fill
                    },
                    ..Default::default()
                },
                depth_stencil: Some(depth(style.write, style.test)),
                multisample: wgpu::MultisampleState {
                    count: SAMPLES,
                    ..Default::default()
                },
                multiview_mask: None,
                cache: None,
            });
        self.pipelines.insert(style, pipeline);
    }

    fn upload(&mut self, geometry: &Arc<Geometry>) -> usize {
        let key = Arc::as_ptr(geometry) as usize;
        let live = self
            .buffers
            .get(&key)
            .is_some_and(|b| b.source.strong_count() > 0);
        if !live {
            let buffer = |label, contents: &[u8], usage| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some(label),
                        contents,
                        usage,
                    })
            };
            let indices: Vec<u8> = geometry
                .indices
                .iter()
                .flat_map(|i| i.to_le_bytes())
                .collect();
            let entry = Buffers {
                source: Arc::downgrade(geometry),
                vertices: buffer(
                    "vertices",
                    &interleave(geometry),
                    wgpu::BufferUsages::VERTEX,
                ),
                indices: buffer("indices", &indices, wgpu::BufferUsages::INDEX),
                count: geometry.indices.len() as u32,
            };
            self.buffers.insert(key, entry);
        }
        key
    }

    fn image(&mut self, path: &Path, texture: &Arc<dds::Texture>) {
        let same = |i: &Image| std::ptr::eq(i.source.as_ptr(), Arc::as_ptr(texture));
        if self.images.get(path).is_some_and(same) {
            return;
        }
        let supported = self
            .device
            .features()
            .contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        let (mut width, mut height) = (texture.width, texture.height);
        let (format, levels, data) = match texture.texels {
            Texels::Block(f) if supported => (
                match f {
                    texpresso::Format::Bc1 => wgpu::TextureFormat::Bc1RgbaUnorm,
                    texpresso::Format::Bc2 => wgpu::TextureFormat::Bc2RgbaUnorm,
                    _ => wgpu::TextureFormat::Bc3RgbaUnorm,
                },
                texture.levels,
                std::borrow::Cow::Borrowed(&texture.bytes),
            ),
            texels => {
                let mut level = match texels {
                    Texels::Block(f) => {
                        let mut out = vec![0; (width * height * 4) as usize];
                        f.decompress(&texture.bytes, width as usize, height as usize, &mut out);
                        out
                    }
                    Texels::Rgba => texture.bytes.clone(),
                };
                // 设备上限以内的最大一级
                let limit = self.device.limits().max_texture_dimension_2d;
                while width.max(height) > limit {
                    (level, width, height) = shrink(&level, width, height);
                }
                let mut all = level.clone();
                let (mut w, mut h, mut levels) = (width, height, 1);
                while w.max(h) > 1 {
                    (level, w, h) = shrink(&level, w, h);
                    all.extend(&level);
                    levels += 1;
                }
                (
                    wgpu::TextureFormat::Rgba8Unorm,
                    levels,
                    std::borrow::Cow::Owned(all),
                )
            }
        };
        let view = self
            .device
            .create_texture_with_data(
                &self.queue,
                &wgpu::TextureDescriptor {
                    label: path.file_name().and_then(|n| n.to_str()),
                    size: wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: levels,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                },
                wgpu::util::TextureDataOrder::LayerMajor,
                &data,
            )
            .create_view(&Default::default());
        let image = Image {
            source: Arc::downgrade(texture),
            view,
            green: slopes(texture),
        };
        self.images.insert(path.to_owned(), image);
    }

    fn resize(&mut self, size: (u32, u32)) {
        if self.target.as_ref().is_some_and(|t| t.size == size) {
            return;
        }
        let surface = |format| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("target"),
                    size: wgpu::Extent3d {
                        width: size.0,
                        height: size.1,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: SAMPLES,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        self.target = Some(Target {
            size,
            color: surface(self.format),
            depth: surface(DEPTH),
        });
    }

    fn style(look: Option<&Look>, mode: Mode, mirrored: bool) -> Style {
        let flags = look.filter(|_| mode == Mode::Map).map_or(0, |l| l.flags);
        let blend = (flags >> 8 & 7) as u8;
        Style {
            blend: if blend > 4 { 0 } else { blend },
            write: flags & 8 == 0,
            test: flags & 16 == 0,
            mirrored,
            wire: mode == Mode::Wire,
        }
    }

    fn buffer(&self, contents: &[u8]) -> wgpu::Buffer {
        self.device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("uniform"),
                contents,
                usage: wgpu::BufferUsages::UNIFORM,
            })
    }

    fn bind(&self, layout: &wgpu::BindGroupLayout, contents: &[u8]) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: self.buffer(contents).as_entire_binding(),
            }],
        })
    }

    fn material(&self, scene: &Scene, piece: &Piece, model: Mat4, mode: Mode) -> wgpu::BindGroup {
        let look = piece.look.as_ref();
        let image = |path: Option<&PathBuf>| {
            path.filter(|p| scene.images.contains_key(*p))
                .and_then(|p| self.images.get(p))
        };
        let diffuse = image(look.and_then(|l| l.diffuse.as_ref()));
        let normal = image(look.and_then(|l| l.normal.as_ref()));
        let specular = image(look.and_then(|l| l.specular.as_ref()));
        let flags = look.map_or(0, |l| l.flags);
        let blended = (1..=4).contains(&(flags >> 8 & 7));
        let bits = [
            diffuse.is_some(),
            normal.is_some(),
            specular.is_some(),
            normal.is_some_and(|n| n.green),
            look.is_some_and(|l| l.iron),
            flags & 64 != 0,
            blended,
        ]
        .into_iter()
        .enumerate()
        .fold(0u32, |sum, (i, on)| sum | u32::from(on) << i);
        let cutoff = [-1., 8. / 256., 136. / 256., 251. / 256.][(flags >> 12 & 3) as usize];
        let mode = [Mode::Map, Mode::Clay, Mode::Wire]
            .iter()
            .position(|m| *m == mode)
            .unwrap_or(0);
        let mut data = matrix(model).to_vec();
        data.extend([piece.tint.x, piece.tint.y, piece.tint.z, scene.heat(piece)]);
        data.extend(look.map_or([1., 0., 0., 0.], |l| l.gloss));
        let skinned = f32::from(Scene::is_skinned(piece));
        data.extend([bits as f32, mode as f32, cutoff, skinned]);
        let buffer = self.buffer(&bytes(data));
        let [diffuse, normal, specular] = [diffuse, normal, specular]
            .map(|i| i.map_or(&self.blank, |i| &i.view))
            .map(wgpu::BindingResource::TextureView);
        let entry = |binding, resource| wgpu::BindGroupEntry { binding, resource };
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.draw_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
                entry(2, diffuse),
                entry(3, normal),
                entry(4, specular),
            ],
        })
    }

    /// 把一帧编码到 `target`，尺寸以像素计。
    pub fn render(
        &mut self,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        size: (u32, u32),
        view: &View<'_>,
    ) {
        self.resize(size);
        self.buffers.retain(|_, b| b.source.strong_count() > 0);
        self.images.retain(|_, i| i.source.strong_count() > 0);
        struct Item {
            style: Style,
            buffers: usize,
            pose: usize,
            bind: wgpu::BindGroup,
        }
        let mut passes = vec![];
        for scene in view.scenes {
            for (path, image) in &scene.images {
                self.image(path, image);
            }
            let poses = scene.palettes().map(|palette| {
                let mut data = [[0f32; 16]; BONES];
                for (slot, m) in data.iter_mut().zip(palette) {
                    *slot = matrix(m);
                }
                self.bind(&self.pose_layout, &bytes(data.into_iter().flatten()))
            });
            let mut items = vec![];
            for piece in scene.pieces.iter().filter(|p| scene.visible(p)) {
                let buffers = self.upload(&piece.geometry);
                let world = scene.world(piece);
                let flip = Mat4::from_scale(Vec3::new(-1., 1., 1.));
                for mirrored in [false, true]
                    .into_iter()
                    .take(1 + usize::from(piece.mirror))
                {
                    let style = Self::style(piece.look.as_ref(), view.mode, mirrored);
                    self.pipeline(style);
                    let model = if mirrored { world * flip } else { world };
                    items.push(Item {
                        style,
                        buffers,
                        pose: Scene::palette_index(piece),
                        bind: self.material(scene, piece, model, view.mode),
                    });
                }
            }
            // 半透明部件画在不透明部件之后，各自保持原有顺序。
            items.sort_by_key(|i| i.style.blend != 0);
            let marks = marks(&scene.strokes(&view.camera), &view.camera);
            let count = marks.len() as u32 / 7;
            let marks = (count > 0).then(|| {
                self.device
                    .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("marks"),
                        contents: &bytes(marks),
                        usage: wgpu::BufferUsages::VERTEX,
                    })
            });
            passes.push((poses, items, marks.map(|m| (m, count))));
        }
        let mut camera = matrix(view.camera.view()).to_vec();
        camera.extend(matrix(view.camera.projection()));
        let frame = self.bind(&self.uniform_layout, &bytes(camera));
        let surface = self.target.as_ref().expect("已按尺寸创建");
        let [r, g, b, a] = view.background;
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("viewport"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &surface.color,
                resolve_target: Some(target),
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r, g, b, a }),
                    store: wgpu::StoreOp::Discard,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &surface.depth,
                depth_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(1.),
                    store: wgpu::StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
        pass.set_bind_group(0, &frame, &[]);
        let half = size.0 / 2;
        for i in 0..passes.len().max(1) {
            if passes.len() == 2 {
                let (x, w) = if i == 0 {
                    (0, half)
                } else {
                    (half, size.0 - half)
                };
                pass.set_viewport(x as f32, 0., w as f32, size.1 as f32, 0., 1.);
                pass.set_scissor_rect(x, 0, w, size.1);
            }
            if let Some((poses, items, _)) = passes.get(i) {
                for item in items {
                    let b = &self.buffers[&item.buffers];
                    pass.set_pipeline(&self.pipelines[&item.style]);
                    pass.set_bind_group(1, &poses[item.pose], &[]);
                    pass.set_bind_group(2, &item.bind, &[]);
                    pass.set_vertex_buffer(0, b.vertices.slice(..));
                    pass.set_index_buffer(b.indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..b.count, 0, 0..1);
                }
            }
            for (on, (buffer, count)) in [(view.grid, &self.grid), (view.axes, &self.axes)] {
                if on {
                    pass.set_pipeline(&self.lines);
                    pass.set_vertex_buffer(0, buffer.slice(..));
                    pass.draw(0..*count, 0..1);
                }
            }
            if let Some((_, _, Some((buffer, count)))) = passes.get(i) {
                pass.set_pipeline(&self.marks);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..*count, 0..1);
            }
        }
    }
}

fn depth(write: bool, test: bool) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: DEPTH,
        depth_write_enabled: Some(write),
        depth_compare: Some(if test {
            wgpu::CompareFunction::LessEqual
        } else {
            wgpu::CompareFunction::Always
        }),
        stencil: Default::default(),
        bias: Default::default(),
    }
}
