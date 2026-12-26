/*
 * [INPUT]: scripts/corpus.sh 下载的真实 MOD
 * [OUTPUT]: 取景、拾取、动作插值和动作选择的断言
 * [POS]: 不需要显卡的三维预览测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Camera, Scene};
use crate::brf::bracket;
use crate::{Catalog, warband::Selection};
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
