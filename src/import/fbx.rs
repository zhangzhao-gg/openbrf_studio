/*
 * [INPUT]: 二进制或文本 FBX
 * [OUTPUT]: 含节点、蒙皮、材质贴图与取样动画的 Scene
 * [POS]: FBX 读取层，单位和坐标轴由 ufbx 统一成米与 Y 轴向上
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Budget, Lost, Node, Offsets, Paint, Part, Scene, Skin, Take, beside, upright};
use anyhow::{Context, Result, anyhow};
use glam::{DMat4, DQuat, DVec3, DVec4};
use std::path::Path;
use ufbx::{
    AllocatorOpts, CoordinateAxes, GeometryTransformHandling, InheritModeHandling, LoadOpts,
    Matrix, SpaceConversion, Transform,
};

fn vector(v: ufbx::Vec3) -> DVec3 {
    DVec3::new(v.x, v.y, v.z)
}

fn matrix(m: &Matrix) -> DMat4 {
    DMat4::from_cols(
        DVec4::new(m.m00, m.m10, m.m20, 0.),
        DVec4::new(m.m01, m.m11, m.m21, 0.),
        DVec4::new(m.m02, m.m12, m.m22, 0.),
        DVec4::new(m.m03, m.m13, m.m23, 1.),
    )
}

fn transform(t: &Transform) -> DMat4 {
    let r = t.rotation;
    DMat4::from_scale_rotation_translation(
        vector(t.scale),
        DQuat::from_xyzw(r.x, r.y, r.z, r.w).normalize(),
        vector(t.translation),
    )
}

fn limit() -> AllocatorOpts {
    AllocatorOpts {
        memory_limit: 2 << 30,
        ..AllocatorOpts::default()
    }
}

pub(super) fn open(file: &Path, fps: f64) -> Result<Scene> {
    let bytes = std::fs::read(file)?;
    let opts = LoadOpts {
        target_axes: CoordinateAxes::right_handed_y_up(),
        target_unit_meters: 1.,
        space_conversion: SpaceConversion::ModifyGeometry,
        geometry_transform_handling: GeometryTransformHandling::ModifyGeometry,
        inherit_mode_handling: InheritModeHandling::Compensate,
        generate_missing_normals: true,
        clean_skin_weights: true,
        // 压缩的数据可以展开成上千倍
        temp_allocator: limit(),
        result_allocator: limit(),
        ..LoadOpts::default()
    };
    let fbx = ufbx::load_memory(&bytes, opts)
        .map_err(|e| anyhow!("不是有效的 FBX：{}", e.description))?;
    let mut scene = Scene {
        basis: upright(),
        ..Scene::default()
    };
    for node in &fbx.nodes {
        scene.nodes.push(Node {
            name: node.element.name.to_string(),
            parent: node.parent.as_ref().map(|p| p.element.typed_id as usize),
            local: transform(&node.local_transform),
        });
    }
    let mut budget = Budget::new();
    for material in &fbx.materials {
        let paint = paint(material, file);
        budget.spend(paint.image.as_ref().map_or(0, Vec::len), 1)?;
        scene.paints.push(paint);
    }
    if scene.paints.is_empty() {
        scene.paints.push(Paint {
            name: "plain".into(),
            image: None,
            color: [0.8, 0.8, 0.8, 1.],
            cutout: false,
            lost: None,
        });
    }
    for skin in &fbx.skin_deformers {
        let joints = skin.clusters.iter().map(|cluster| {
            let bone = cluster.bone_node.as_ref().context("蒙皮引用了缺失的骨骼")?;
            let node = bone.element.typed_id as usize;
            Ok((node, matrix(&cluster.geometry_to_bone)))
        });
        scene.skins.push(Skin {
            joints: joints.collect::<Result<_>>()?,
        });
    }
    for mesh in fbx.nodes.iter().filter_map(|n| n.mesh.as_ref()) {
        let shapes = mesh.blend_deformers.iter().flat_map(|d| d.channels.iter());
        let shapes: Vec<_> = shapes.filter_map(|c| c.target_shape.as_ref()).collect();
        let skin = mesh.skin_deformers.iter().next();
        let links = skin.map_or(0, |s| s.max_weights_per_vertex);
        // 位置、法线、贴图坐标、权重和三角面，每个形变再加一份位置和法线
        let each = 96 + 16 * links + 48 * shapes.len();
        budget.spend(mesh.num_triangles.saturating_mul(3), each)?;
        budget.spend(mesh.num_vertices, 48 * shapes.len())?;
        let names = shapes.iter().map(|s| s.element.name.len()).sum();
        budget.spend(mesh.material_parts.len(), names)?;
    }
    for node in &fbx.nodes {
        if let Some(mesh) = &node.mesh {
            parts(node, mesh, &mut scene)?;
        }
    }
    for stack in &fbx.anim_stacks {
        let seconds = stack.time_end - stack.time_begin;
        let poses = budget.samples(seconds, fps, fbx.nodes.len())?.map(|time| {
            let time = stack.time_begin + time;
            let nodes = fbx.nodes.iter();
            nodes
                .map(|n| transform(&ufbx::evaluate_transform(&stack.anim, n, time)))
                .collect()
        });
        scene.takes.push(Take {
            name: stack.element.name.to_string(),
            seconds,
            poses: poses.collect(),
        });
    }
    Ok(scene)
}

fn paint(material: &ufbx::Material, file: &Path) -> Paint {
    let map = &material.fbx.diffuse_color;
    let color = map.value_vec4;
    let image = map.texture.as_ref().and_then(|texture| {
        if !texture.content.is_empty() {
            return Some(texture.content.to_vec());
        }
        std::fs::read(beside(file, &texture.relative_filename)?).ok()
    });
    let wanted = map.texture.as_ref().filter(|_| image.is_none());
    let lost = wanted.map(|t| crate::filename(Path::new(&t.relative_filename.replace('\\', "/"))));
    Paint {
        name: material.element.name.to_string(),
        color: if image.is_some() {
            [1.; 4]
        } else {
            [color.x, color.y, color.z, 1.].map(|v| v as f32)
        },
        image,
        cutout: material.fbx.transparency_color.texture.is_some(),
        lost: lost.map(Lost::File),
    }
}

/// 一个网格按材质拆成几部分，每个三角面角单独成为一个顶点。
fn parts(node: &ufbx::Node, mesh: &ufbx::Mesh, scene: &mut Scene) -> Result<()> {
    let skin = mesh.skin_deformers.iter().next();
    let blends: Vec<_> = mesh
        .blend_deformers
        .iter()
        .flat_map(|d| d.channels.iter())
        .filter_map(|c| c.target_shape.as_ref())
        .map(|shape| {
            let mut moved = vec![(DVec3::ZERO, DVec3::ZERO); mesh.num_vertices];
            for (i, vertex) in shape.offset_vertices.iter().enumerate() {
                let normal = shape
                    .normal_offsets
                    .get(i)
                    .map_or(DVec3::ZERO, |v| vector(*v));
                if let Some(slot) = moved.get_mut(*vertex as usize) {
                    *slot = (vector(shape.position_offsets[i]), normal);
                }
            }
            (shape.element.name.to_string(), moved)
        })
        .collect();
    let mut corners = vec![0u32; mesh.max_face_triangles * 3];
    for (slot, group) in mesh.material_parts.iter().enumerate() {
        if group.num_triangles == 0 {
            continue;
        }
        // 实例可以给同一个网格换材质
        let material = node
            .materials
            .get(slot)
            .or_else(|| mesh.materials.get(slot));
        let mut part = Part {
            node: node.element.typed_id as usize,
            skin: skin.map(|s| s.element.typed_id as usize),
            paint: material.map_or(0, |m| m.element.typed_id as usize),
            positions: vec![],
            normals: vec![],
            uv: vec![],
            weights: vec![],
            faces: vec![],
            shapes: blends
                .iter()
                .map(|(name, _)| Offsets {
                    name: name.clone(),
                    positions: vec![],
                    normals: vec![],
                })
                .collect(),
        };
        for face in group.face_indices.iter() {
            let face = mesh.faces[*face as usize];
            let count = ufbx::triangulate_face(&mut corners, mesh, face) as usize;
            for triangle in corners[..count * 3].as_chunks::<3>().0 {
                let first = u32::try_from(part.positions.len())?;
                part.faces.push([first, first + 1, first + 2]);
                for &corner in triangle {
                    let corner = corner as usize;
                    let vertex = mesh.vertex_indices[corner] as usize;
                    part.positions.push(vector(mesh.vertices[vertex]));
                    part.normals.push(vector(mesh.vertex_normal[corner]));
                    part.uv.push(if mesh.vertex_uv.exists {
                        let uv = mesh.vertex_uv[corner];
                        [uv.x as f32, 1. - uv.y as f32]
                    } else {
                        [0.; 2]
                    });
                    let links = skin.and_then(|s| {
                        let v = s.vertices.get(vertex)?;
                        let range =
                            v.weight_begin as usize..(v.weight_begin + v.num_weights) as usize;
                        s.weights.get(range)
                    });
                    let links = links.unwrap_or_default().iter();
                    part.weights.push(
                        links
                            .filter(|w| w.weight > 0.)
                            .map(|w| (w.cluster_index as usize, w.weight))
                            .collect(),
                    );
                    for (shape, (_, moved)) in part.shapes.iter_mut().zip(&blends) {
                        shape.positions.push(moved[vertex].0);
                        shape.normals.push(moved[vertex].1);
                    }
                }
            }
        }
        scene.parts.push(part);
    }
    Ok(())
}
