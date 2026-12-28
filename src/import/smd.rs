/*
 * [INPUT]: 已换成 BRF 坐标的 SMD
 * [OUTPUT]: 保留原骨骼名和初始姿势的 Scene
 * [POS]: 让 SMD 也能带入新骨架，对应到已有骨架的导入在 transfer/smd.rs
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Node, Paint, Part, Scene, Skin, Take};
use crate::smd::{Joint, Smd};
use anyhow::{Context, Result, ensure};
use glam::{DMat4, Vec3};
use std::path::Path;

fn matrix(joint: &Joint) -> DMat4 {
    DMat4::from_rotation_translation(joint.turn, joint.position)
}

pub(super) fn open(file: &Path, fps: f64) -> Result<Scene> {
    let smd = Smd::parse(&String::from_utf8_lossy(&std::fs::read(file)?))?;
    let ((_, rest), frames) = smd.poses.split_first().context("SMD 没有骨架姿势")?;
    let mut scene = Scene {
        basis: DMat4::IDENTITY,
        ..Scene::default()
    };
    for ((name, parent), joint) in smd.bones.iter().zip(rest) {
        scene.nodes.push(Node {
            name: name.clone(),
            parent: usize::try_from(*parent).ok(),
            local: matrix(joint),
        });
    }
    scene.checked()?;
    let world = scene.rest();
    scene.skins.push(Skin {
        joints: world.iter().map(DMat4::inverse).enumerate().collect(),
    });
    for (material, corners) in &smd.triangles {
        let paint = scene.paints.iter().position(|p| p.name == *material);
        let paint = paint.unwrap_or_else(|| {
            scene.paints.push(Paint {
                name: material.clone(),
                image: None,
                color: [1.; 4],
                cutout: false,
                lost: None,
            });
            scene.parts.push(Part {
                node: 0,
                skin: Some(0),
                paint: scene.paints.len() - 1,
                positions: vec![],
                normals: vec![],
                uv: vec![],
                weights: vec![],
                faces: vec![],
                shapes: vec![],
            });
            scene.paints.len() - 1
        });
        let part = &mut scene.parts[paint];
        let first = u32::try_from(part.positions.len())?;
        part.faces.push([first, first + 1, first + 2]);
        for corner in corners {
            part.positions.push(Vec3::from(corner.position).as_dvec3());
            part.normals.push(Vec3::from(corner.normal).as_dvec3());
            part.uv.push(corner.uv);
            let links = corner.weights.iter();
            part.weights
                .push(links.map(|&(b, w)| (b, f64::from(w))).collect());
        }
    }
    if !frames.is_empty() {
        let times = frames.iter().map(|f| f.0);
        ensure!(
            times.clone().zip(times.skip(1)).all(|(a, b)| b == a + 1),
            "SMD 的动画帧不连续，请逐帧导出"
        );
        let name = file.file_stem().and_then(|s| s.to_str());
        scene.takes.push(Take {
            name: name.unwrap_or("motion").to_owned(),
            // SMD 只有帧号，没有时间
            seconds: (frames.len() - 1) as f64 / fps,
            poses: frames
                .iter()
                .map(|(_, joints)| joints.iter().map(matrix).collect())
                .collect(),
        });
    }
    Ok(scene)
}
