/*
 * [INPUT]: 头部物品的标志、模型的骨骼权重与包围盒、人物骨架
 * [OUTPUT]: 进游戏后会错位的头盔、原因，以及可直接用于变换编辑的旋转和平移
 * [POS]: 资源检查的一项，只读已建立的索引
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Catalog, Skeleton, smd::rest};
use glam::{DQuat, DVec3, EulerRot};
use serde_json::{Value, json};

/// itp_attach_armature，模型随全身骨架变形。没有它时模型固定在头部骨骼上，
/// 而头骨的局部 Z 轴朝前，画在身高处的模型会偏到身前。
const ARMATURE: u64 = 0xf00;
/// 固定在头骨上的模型以头骨为原点，绑定骨架的模型画在 1.5 米左右的身高处。
/// 公开 MOD 与官方模块的九百多件头盔中，前者离原点最远 0.42 米，后者最近 1.45 米。
const HEIGHT: f32 = 0.9;

pub(super) fn misplaced(c: &Catalog) -> Vec<Value> {
    let heads = c.roster.items.iter().filter(|it| it.slot == "head");
    let models = heads.filter_map(|it| Some((it, it.model("default")?)));
    models
        .filter_map(|(it, model)| {
            let meshes = || model.parts.iter().map(|&id| &c.meshes[id].record);
            let bounds = meshes().filter_map(|m| m.bounds.as_ref());
            let (min, max) = bounds.fold(([f32::MAX; 3], [f32::MIN; 3]), |(min, max), b| {
                let min = std::array::from_fn(|i| b.min[i].min(min[i]));
                (min, std::array::from_fn(|i| b.max[i].max(max[i])))
            });
            if min[0] > max[0] {
                return None;
            }
            let high = (0..3).any(|i| (min[i] + max[i]).abs() / 2. > HEIGHT);
            let bound = meshes().all(|m| m.bones > 0);
            let armature = it.flags & ARMATURE == ARMATURE;
            let error = match (armature, bound, high) {
                (false, _, false) | (true, true, true) => return None,
                (false, true, true) => {
                    "模型绑定了骨骼，物品却没有 itp_attach_armature，进游戏会偏到身前约 1.6 米。给物品加上这个标志"
                }
                (false, false, true) => {
                    "模型画在身高处，却固定在头部骨骼上，进游戏会偏到身前约 1.6 米。把模型换到头骨坐标"
                }
                (true, false, false) => {
                    "物品带 itp_attach_armature，模型却没有绑定骨骼，会落在脚下。去掉物品的这个标志"
                }
                (true, false, true) => {
                    "物品带 itp_attach_armature，模型却没有绑定骨骼，不会跟着头转动。绑定骨骼，或去掉标志并把模型换到头骨坐标"
                }
                (true, true, false) => {
                    "模型绑定了骨骼，却画在原点附近，会落在脚下。去掉物品的 itp_attach_armature"
                }
            };
            let mut row = json!({"type":"helmet","item":it.index,"model":model.name,"error":error});
            if high && !bound {
                row["fix"] = fix(c, it.index).unwrap_or_default();
            }
            Some(row)
        })
        .collect()
}

/// 从模型空间换到头骨坐标的变换，参数与 edit transform 相同。
fn fix(c: &Catalog, item: usize) -> Option<Value> {
    let named = c.roster.skins.first().map(|s| s.skeleton.as_str());
    let all = || c.skeletons.iter().map(|s| &s.record);
    let worn = all().find(|s| named.is_some_and(|n| n.eq_ignore_ascii_case(&s.name)));
    let (skeleton, (turn, origin)) = worn
        .into_iter()
        .chain(all())
        .find_map(|s| Some((s, head(s)?)))?;
    let back = turn.inverse();
    let (z, y, x) = back.to_euler(EulerRot::ZYX);
    let round = |v: f64| (v * 10000.).round() / 10000.;
    let rotate = [x, y, z].map(|v| round(v.to_degrees()));
    let offset = (back * -origin).to_array().map(round);
    let model = c.roster.items[item].model("default")?;
    let meshes = model.parts.iter().map(|&id| {
        let mesh = &c.meshes[id];
        json!({"mesh":mesh.record.name,"archive":c.summary.archives[mesh.source].file})
    });
    Some(json!({
        "skeleton": skeleton.name,
        "rotate": rotate,
        "offset": offset,
        "meshes": meshes.collect::<Vec<_>>(),
    }))
}

/// 头骨在初始姿势中的朝向和位置。
fn head(skeleton: &Skeleton) -> Option<(DQuat, DVec3)> {
    let bones = &skeleton.bones;
    let named = |name: &str| name.eq_ignore_ascii_case("head");
    let mut at = bones.iter().position(|b| named(&b.name))?;
    let (mut turn, mut origin) = (DQuat::IDENTITY, DVec3::ZERO);
    loop {
        let joint = rest(&bones[at]);
        origin = joint.position + joint.turn * origin;
        turn = joint.turn * turn;
        // 读取骨架时已确认层级不成环
        match usize::try_from(bones[at].parent) {
            Ok(parent) => at = parent,
            Err(_) => return Some((turn, origin)),
        }
    }
}
