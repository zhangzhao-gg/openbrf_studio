/*
 * [INPUT]: scripts/corpus.sh 下载的真实 MOD，scripts/models.sh 下载的公开模型
 * [OUTPUT]: 取景、拾取、动作插值、动作选择和导入模型的骨骼的断言
 * [POS]: 不需要显卡的三维预览测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Camera, Grip, Motion, Scene};
use crate::brf::bracket;
use crate::{
    Catalog,
    import::{BONES, Options, WIDE},
    transfer::{Import, Op, Request, transfer},
    warband::{Capsule, Selection},
};
use glam::Vec3;
use std::path::Path;

fn modules() -> Vec<(&'static str, Catalog)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus");
    ["gekokujo", "undead-calradia", "swconquest", "tld"]
        .into_iter()
        .filter(|name| root.join(name).join("module.ini").is_file())
        .map(|name| (name, Catalog::open(&root.join(name), None).unwrap()))
        .collect()
}

fn bare(item: usize) -> Selection {
    Selection {
        item: Some(item),
        bare: Some(true),
        ..Selection::default()
    }
}

/// 能单独显示的物品，均匀取出若干件。
fn items(c: &Catalog, count: usize) -> Vec<Scene> {
    let shown = c
        .roster
        .items
        .iter()
        .filter(|i| i.models.iter().any(|m| !m.parts.is_empty()));
    let shown: Vec<_> = shown.collect();
    let step = shown.len().div_ceil(count).max(1);
    let scenes = shown.iter().step_by(step);
    scenes
        .filter_map(|i| c.outfit_scene(&bare(i.index), false).ok())
        .collect()
}

#[test]
fn framing_contains_every_visible_vertex() {
    for (name, c) in modules() {
        let mut scenes = items(&c, 12);
        let dressed = c.roster.troops.iter().filter(|t| t.level > 0).take(4);
        scenes.extend(dressed.filter_map(|t| {
            let troop = Selection {
                troop: Some(t.index),
                ..Selection::default()
            };
            c.outfit_scene(&troop, false).ok()
        }));
        for scene in &scenes {
            for angle in [0., 90., -155.] {
                for aspect in [0.29, 0.8, 1.6, 3.] {
                    let mut camera = Camera::new(aspect);
                    camera.frame(&[scene], angle, false);
                    let matrix = camera.projection() * camera.view();
                    scene.vertices(|p| {
                        let q = matrix.project_point3(p);
                        assert!(
                            q.x.abs() <= 1. && q.y.abs() <= 1. && (0. ..=1.).contains(&q.z),
                            "{name} 角度 {angle} 宽高比 {aspect}：{q}"
                        );
                    });
                }
            }
        }
    }
}

#[test]
fn a_ray_through_a_triangle_picks_that_mesh() {
    for (name, c) in modules() {
        let whole = |m: &crate::Mesh| m.triangles > 20 && m.triangles < 4000;
        let meshes = (0..c.meshes.len()).filter(|&i| whole(&c.meshes[i].record));
        for id in meshes.step_by((c.meshes.len() / 20).max(1)) {
            let scene = c.mesh_scene(&[id]).unwrap();
            let mut camera = Camera::new(1.);
            camera.frame(&[&scene], 30., false);
            let g = c.geometry(id).unwrap();
            let base = scene.orientation.matrix();
            let corner = |i: u32| Vec3::from_slice(&g.positions[i as usize * 3..]);
            for face in g.indices.chunks(3).step_by(g.indices.len() / 30 + 1) {
                let [a, b, c] = [corner(face[0]), corner(face[1]), corner(face[2])];
                let normal = (b - a).cross(c - a);
                let center = base.transform_point3((a + b + c) / 3.);
                let direction = (center - camera.eye).normalize();
                // 与视线几乎平行的面没有可靠的交点
                let facing = base
                    .transform_vector3(normal.normalize_or_zero())
                    .dot(direction);
                if normal.length() < 1e-6 || facing.abs() < 0.05 {
                    continue;
                }
                assert_eq!(
                    scene.pick(camera.eye, direction),
                    Some(id),
                    "{name} 网格 {id}"
                );
                assert_eq!(scene.pick(camera.eye, -direction), None, "{name} 网格 {id}");
            }
        }
    }
}

#[test]
fn key_frames_are_reached_exactly() {
    let mut tracks = 0;
    for (_, c) in modules() {
        for id in (0..c.animations.len()).step_by((c.animations.len() / 12).max(1)) {
            let Ok(clip) = c.clip(id) else { continue };
            for track in &clip.rotations {
                for pair in track.windows(2) {
                    let ((start, a), (end, b)) = (pair[0], pair[1]);
                    // 真实轨道里有时间相同的重复帧，以后一帧为准
                    if start == end {
                        continue;
                    }
                    assert_eq!(bracket(track, start as f32), Some((a, b, 0.)));
                    let middle = (start + end) as f32 / 2.;
                    assert_eq!(bracket(track, middle), Some((a, b, 0.5)));
                }
                let (Some(&(start, first)), Some(&(end, last))) = (track.first(), track.last())
                else {
                    continue;
                };
                assert_eq!(bracket(track, start as f32 - 5.), Some((first, first, 0.)));
                assert_eq!(bracket(track, end as f32 + 5.), Some((last, last, 0.)));
                tracks += 1;
            }
        }
    }
    eprintln!("核对了 {tracks} 条轨道");
}

#[test]
fn motions_fit_the_skeleton() {
    for (name, c) in modules() {
        for action in &c.roster.actions {
            for bones in [16, 20, 28] {
                let Ok(motion) = c.motion(&action.name, bones, None) else {
                    // 没有任何变体的骨骼数相符
                    let fits = action.variants.iter().any(|v| {
                        let clip = v.clip.map(|i| c.animations[i].record.bones as usize);
                        v.seconds > 0. && clip == Some(bones)
                    });
                    assert!(!fits, "{name} {}", action.name);
                    continue;
                };
                assert!(motion.seconds > 0.);
                assert_eq!(motion.clip.rotations.len(), bones, "{name} {}", action.name);
            }
        }
    }
}

/// 把一个公开模型导入到临时 MOD。模型由 scripts/models.sh 下载。
fn imported(model: &str, name: &str, options: Options) -> Option<(tempfile::TempDir, Catalog)> {
    let local = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/models");
    let file = local.join(model);
    if !file.is_file() {
        eprintln!("跳过，缺少 {model}");
        return None;
    }
    let folder = tempfile::tempdir().unwrap();
    // 只需要一个能加载的空 MOD
    std::fs::create_dir(folder.path().join("Resource")).unwrap();
    std::fs::create_dir(folder.path().join("Textures")).unwrap();
    std::fs::write(folder.path().join("module.ini"), "module_name = rig\n").unwrap();
    let mut request = Request::new(Op::Model);
    (request.create, request.archive) = (true, format!("{name}.brf"));
    (request.file, request.name) = (Some(file), Some(name.into()));
    request.import = Some(Import {
        options,
        ..Import::default()
    });
    let c = Catalog::open_explicit(folder.path(), None).unwrap();
    let plan = transfer(&c, &request, None).unwrap();
    transfer(&c, &request, Some(&plan.token)).unwrap();
    let c = Catalog::open_explicit(folder.path(), None).unwrap();
    Some((folder, c))
}

/// 真实的狐狸模型，来自 Khronos 的 glTF 示例。
fn fox() -> Option<(tempfile::TempDir, Catalog)> {
    imported("Fox.glb", "fox", Options::default())
}

fn points(scene: &Scene) -> Vec<Vec3> {
    let mut out = vec![];
    scene.vertices(|p| out.push(p));
    out
}

fn walking(c: &Catalog, phase: f32) -> Scene {
    let ids: Vec<_> = (0..c.meshes.len()).collect();
    let mut scene = c.rig_scene(&ids, None).unwrap();
    let clips = c.animations.iter();
    let walk = clips
        .map(|a| &a.record.name)
        .position(|n| n == "fox_walk")
        .unwrap();
    let motion = Motion {
        clip: c.clip(walk).unwrap(),
        start: 0,
        end: 21,
        seconds: 0.708,
    };
    scene.pose(Some(&motion), None, phase).unwrap();
    scene
}

#[test]
fn a_rigged_model_keeps_its_shape_until_it_moves() {
    let Some((_folder, c)) = fox() else { return };
    let ids: Vec<_> = (0..c.meshes.len()).collect();
    let still = points(&c.mesh_scene(&ids).unwrap());
    let mut rigged = c.rig_scene(&ids, None).unwrap();
    // 文件里的 24 个关节有两个空的根，不带动皮肤
    assert_eq!(rigged.joints().len(), 22);
    let pairs = still.iter().zip(points(&rigged));
    let worst = pairs.map(|(a, b)| a.distance(b)).fold(0., f32::max);
    assert!(worst < 1e-3, "绑定姿势下偏离 {worst}");
    rigged = walking(&c, 0.5);
    // 直接从 GLB 的关键帧算出的头部位置
    let head = rigged.joints().into_iter().find(|j| j.name == "b_Head_05");
    let head = head.unwrap().position;
    let known = Vec3::new(0.139, 39.528, 56.071);
    assert!(head.distance(known) < 0.8, "行走到一半时头在 {head}");
    let pairs = still.iter().zip(points(&rigged));
    let moved = pairs.map(|(a, b)| a.distance(b)).fold(0., f32::max);
    assert!(moved > 0.1 * still.iter().map(|p| p.y).fold(0., f32::max));
}

/// 装有 limits 插件时才能用的骨架也能预览。
#[test]
fn a_model_with_more_bones_than_the_engine_is_shown() {
    let options = Options {
        max_bones: WIDE,
        ..Options::default()
    };
    let Some((_folder, c)) = imported("Bee.glb", "bee", options) else {
        return;
    };
    let ids: Vec<_> = (0..c.meshes.len()).collect();
    let still = points(&c.mesh_scene(&ids).unwrap());
    let rigged = c.rig_scene(&ids, None).unwrap();
    assert!(rigged.joints().len() > BONES);
    let size = still.iter().map(|p| p.length()).fold(0., f32::max);
    let pairs = still.iter().zip(points(&rigged));
    let worst = pairs.map(|(a, b)| a.distance(b)).fold(0., f32::max);
    assert!(
        worst < size * 1e-4,
        "绑定姿势下偏离 {worst}，模型大小 {size}"
    );
}

#[test]
fn a_bone_is_picked_where_it_is_drawn() {
    let Some((_folder, c)) = fox() else { return };
    for phase in [0., 0.4] {
        let mut scene = walking(&c, phase);
        scene.marks.bones = true;
        let base = scene.orientation.matrix();
        for angle in [35., 90.] {
            let mut camera = Camera::new(1.4);
            camera.frame(&[&scene], angle, false);
            let joints = scene.joints();
            let at: Vec<_> = joints
                .iter()
                .map(|j| camera.project(base.transform_point3(j.position)).unwrap())
                .collect();
            for (bone, p) in at.iter().enumerate() {
                let hit = scene.pick_bone(&camera, p.x, p.y).expect("点在骨骼上");
                // 从侧面看左右两根重合时，任选其一
                assert!(at[hit].distance(*p) < 1e-3, "{} {angle}", joints[bone].name);
            }
            assert_eq!(scene.pick_bone(&camera, 0.01, 0.01), None);
        }
    }
}

#[test]
fn a_dragged_end_follows_the_pointer() {
    let Some((_folder, c)) = fox() else { return };
    let mut scene = walking(&c, 0.3);
    let head = scene.joints().iter().position(|j| j.name == "b_Head_05");
    let head = head.unwrap();
    let mut camera = Camera::new(1.4);
    camera.frame(&[&scene], 60., false);
    scene.marks.selected = Some(head);
    scene.marks.capsules = vec![None; 22];
    let size = scene.joints()[head].position.length();
    scene.marks.capsules[head] = Some(Capsule {
        from: [0.; 3],
        to: [0., size * 0.4, 0.],
        radius: size * 0.1,
    });
    // 拖过之后，指针所在的位置仍然是同一个点
    for (grip, (x, y)) in [
        (Grip::From, (0.4, 0.6)),
        (Grip::To, (0.55, 0.3)),
        (Grip::From, (0.7, 0.7)),
    ] {
        let next = scene.drag_grip(&camera, grip, x, y).unwrap();
        scene.marks.capsules[head] = Some(next);
        assert_eq!(scene.pick_grip(&camera, x, y), Some(grip));
    }
    let before = scene.marks.capsules[head].unwrap();
    let wide = scene.drag_grip(&camera, Grip::Radius, 0.2, 0.2).unwrap();
    assert_eq!((wide.from, wide.to), (before.from, before.to));
    assert!(wide.radius > before.radius);
}
