/*
 * [INPUT]: 换算好的 Model，和各部位用哪根骨骼的指定
 * [OUTPUT]: 按引擎固定编号重新排好的骨骼，带挂武器和头盔用的定位点
 * [POS]: 种族和坐骑的最后一步，只当资源导入的骨架不经过这里
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 引擎按编号而不是名称使用骨骼，编号写在程序里。骨骼不够多时它会读写到数组外面。
use super::Model;
use crate::Bone;
use anyhow::{Context, Result};
use glam::{DMat3, DQuat, DVec3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// 头盔和视线用的头。
const HEAD: usize = 9;
/// 左手和右手拿的东西。
const LEFT: usize = 14;
const RIGHT: usize = 19;
/// 0 到 6 号是下半身。动作带 acf_enforce_lowerbody 时，上半身可以同时播放另一个动作。
/// 大腿和小腿排在这里，剩下的编号留给脊柱，否则头轮不到 9 号。
const LEGS: [usize; 4] = [1, 2, 3, 4];
/// 原版的腰、胸和头朝向相同，鞘、背着的盾和头盔按这个朝向挂在上面。
const UPRIGHT: [usize; 3] = [0, 8, HEAD];
/// 当人用的骨架至少要有的骨骼数。
const PERSON: usize = 20;
/// 上下坡时引擎转动坐骑的这几根骨骼，在原版马身上是四条腿。
const SLOPE: [usize; 4] = [8, 13, 18, 22];
/// 当坐骑用的骨架至少要有的骨骼数。
const MOUNT: usize = 23;

/// 各部位用哪根骨骼，写模型文件里的名称。不写时按名称猜。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Grips {
    pub head: Option<String>,
    pub left_hand: Option<String>,
    pub right_hand: Option<String>,
}

/// 实际采用的骨骼。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
pub struct Found {
    pub head: Option<String>,
    pub left_hand: Option<String>,
    pub right_hand: Option<String>,
    /// 从左右手的位置看，模型没有面朝前方，还要绕竖直轴转这么多度。
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub turn: Option<f64>,
    /// 双腿排在下半身的编号里，可以边走边攻击。
    pub split: bool,
    /// 骨骼已到上限，没有加上的定位点。
    pub missing: Vec<String>,
    /// 模型里的全部骨骼，头和手可以从中指定。
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bones: Vec<String>,
}

/// 加在一根骨骼下的定位点。
struct Point {
    name: &'static str,
    parent: usize,
    turn: DQuat,
    at: DVec3,
}

enum Item {
    Real(usize),
    Point(Point),
    Spare,
}

/// 名称里去掉空格、符号和常见前缀，便于比较。
fn plain(name: &str) -> String {
    let name = name
        .rsplit([':', '|'])
        .next()
        .unwrap_or(name)
        .to_lowercase();
    let name = name.strip_prefix("mixamorig").unwrap_or(&name).to_owned();
    name.chars().filter(char::is_ascii_alphanumeric).collect()
}

/// 名称标明的左右。
fn side(name: &str) -> Option<bool> {
    let name = name.to_lowercase();
    let words: Vec<_> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let marked = |word: &str, letter: &str| name.contains(word) || words.contains(&letter);
    match (marked("left", "l"), marked("right", "r")) {
        (true, false) => Some(false),
        (false, true) => Some(true),
        _ => None,
    }
}

struct Body<'a> {
    bones: &'a [Bone],
    /// 静止时在模型空间的朝向和位置。
    world: Vec<(DQuat, DVec3)>,
    height: f64,
}

impl<'a> Body<'a> {
    fn new(bones: &'a [Bone], height: f64) -> Self {
        let mut world: Vec<(DQuat, DVec3)> = vec![];
        for bone in bones {
            let axes = DMat3::from_cols_slice(&bone.axes.map(f64::from));
            let turn = DQuat::from_mat3(&axes).normalize();
            let at = DVec3::from_array(bone.position.map(f64::from));
            world.push(match usize::try_from(bone.parent) {
                Ok(p) => (world[p].0 * turn, world[p].1 + world[p].0 * at),
                Err(_) => (turn, at),
            });
        }
        Self {
            bones,
            world,
            height,
        }
    }

    fn parent(&self, bone: usize) -> Option<usize> {
        usize::try_from(self.bones[bone].parent).ok()
    }
    /// 从自己到根。
    fn chain(&self, bone: usize) -> impl Iterator<Item = usize> {
        std::iter::successors(Some(bone), |&b| self.parent(b))
    }

    /// 指定的骨骼，或名称符合的骨骼里最靠近根的一根。
    fn find(&self, wanted: Option<&String>, guess: impl Fn(&str) -> bool) -> Result<Option<usize>> {
        if let Some(name) = wanted {
            let mut all = self.bones.iter();
            let at = all.position(|b| plain(&b.name) == plain(name));
            return Ok(Some(at.with_context(|| format!("骨架没有骨骼 {name}"))?));
        }
        let fits = (0..self.bones.len()).filter(|&b| guess(&self.bones[b].name));
        let fits: Vec<usize> = fits.collect();
        let depth = |b: usize| self.chain(b).count();
        let top = fits.iter().map(|&b| depth(b)).min().unwrap_or(0);
        // 有的手掌分成并排的几根，取中间的一根
        let fits: Vec<usize> = fits.into_iter().filter(|&b| depth(b) == top).collect();
        let middle = fits.iter().map(|&b| self.world[b].1).sum::<DVec3>() / fits.len() as f64;
        let away = |b: usize| self.world[b].1.distance(middle);
        Ok(fits
            .into_iter()
            .min_by(|&a, &b| away(a).total_cmp(&away(b))))
    }

    fn point(&self, name: &'static str, parent: usize, axes: DMat3, at: DVec3) -> Point {
        let (turn, base) = self.world[parent];
        let up = turn.inverse();
        Point {
            name,
            parent,
            turn: (up * DQuat::from_mat3(&axes)).normalize(),
            at: up * (at - base),
        }
    }

    /// 原版骨架静止时平举双臂，武器的刀身是 Y 轴、朝正前方，X 轴沿手臂向右。
    /// 手臂下垂的姿势里同样以正前方为刀身的方向。
    fn hand(&self, bone: usize, right: bool) -> Point {
        let at = self.world[bone].1;
        let elbow = self.parent(bone).map_or(at, |p| self.world[p].1);
        let across = if right { DVec3::X } else { DVec3::NEG_X };
        let arm = (at - elbow).try_normalize().unwrap_or(across);
        let x = if right { arm } else { -arm };
        let ahead = |to: DVec3| (to - x * to.dot(x)).try_normalize();
        let front = if x.y.abs() > 0.9 { DVec3::Z } else { DVec3::Y };
        let y = ahead(front).unwrap_or_else(|| x.any_orthonormal_vector());
        let axes = DMat3::from_cols(x, y, x.cross(y));
        let name = if right { "point_right" } else { "point_left" };
        // 原版从手腕到握点 6 厘米，身高 1.8 米
        self.point(name, bone, axes, at + arm * self.height * 0.035)
    }

    /// 从腰部分出、一直到最低处的两条腿，每条取大腿和小腿。
    fn legs(&self, upper: &[usize]) -> Option<[usize; 4]> {
        let body: Vec<usize> = upper.iter().flat_map(|&b| self.chain(b)).collect();
        let hips = *body.iter().find(|&&b| self.parent(b).is_none())?;
        let low = |b: usize| self.world[b].1.z;
        let mut found = vec![];
        for top in (0..self.bones.len()).filter(|&b| self.parent(b) == Some(hips)) {
            if body.contains(&top) {
                continue;
            }
            let below = (0..self.bones.len()).filter(|&b| self.chain(b).any(|c| c == top));
            let foot = below.min_by(|&a, &b| low(a).total_cmp(&low(b)))?;
            let mut leg: Vec<usize> = self.chain(foot).take_while(|&b| b != hips).collect();
            leg.reverse();
            if leg.len() >= 3 && low(foot) < low(hips) - self.height * 0.25 {
                found.push([leg[0], leg[1]]);
            }
        }
        let [mut a, mut b] = <[_; 2]>::try_from(found).ok()?;
        if self.world[a[0]].1.x > self.world[b[0]].1.x {
            std::mem::swap(&mut a, &mut b);
        }
        Some([a[0], a[1], b[0], b[1]])
    }
}

/// 每个编号上站哪根骨骼，父骨骼总在前面。固定编号的骨骼排不下时返回空。
struct Queue<'a> {
    body: &'a Body<'a>,
    /// 带动皮肤的骨骼。
    skinned: Vec<bool>,
    mount: bool,
    least: usize,
    most: usize,
}

impl Queue<'_> {
    fn order(&self, mut wanted: BTreeMap<usize, Item>) -> Option<Vec<Item>> {
        let count = self.body.bones.len();
        let base = |item: &Item| match item {
            Item::Real(b) => self.body.parent(*b),
            Item::Point(p) => Some(p.parent),
            Item::Spare => None,
        };
        let real = |item: &Item| match item {
            Item::Real(b) => Some(*b),
            _ => None,
        };
        // 站在固定编号上的骨骼不参加普通排队
        let fixed: Vec<usize> = wanted.values().filter_map(real).collect();
        let points = wanted.len() - fixed.len();
        let mut room = self.most.checked_sub(count + points)?;
        let mut placed = vec![false; count];
        let mut order: Vec<Item> = vec![];
        loop {
            let slot = order.len();
            let rest = placed.iter().any(|p| !p);
            if !rest && wanted.is_empty() && slot >= self.least {
                return Some(order);
            }
            let next = if let Some(item) = wanted.remove(&slot) {
                if base(&item).is_some_and(|b| !placed[b]) {
                    return None;
                }
                item
            } else {
                let open = |b: &usize| {
                    let parent = self.body.parent(*b);
                    !placed[*b] && !fixed.contains(b) && parent.is_none_or(|p| placed[p])
                };
                // 先放后面的固定编号所依赖的骨骼，免得到时候父骨骼还没有位置
                let mut later = wanted.values().filter_map(base);
                let needed = later.find_map(|b| self.body.chain(b).find(open));
                let any = needed.or_else(|| (0..count).find(open));
                let swings = self.mount && SLOPE.contains(&slot);
                let idle = (0..count).filter(open).find(|&b| !self.skinned[b]);
                match (swings, idle, any) {
                    (true, Some(bone), _) => Item::Real(bone),
                    (true, None, _) | (_, _, None) if room > 0 => {
                        room -= 1;
                        Item::Spare
                    }
                    (_, _, Some(bone)) => Item::Real(bone),
                    _ => return None,
                }
            };
            // 其余骨骼的上级都从 0 号算起，这里不是根时层级会指向自己
            if slot == 0 && !matches!(next, Item::Real(b) if self.body.parent(b).is_none()) {
                return None;
            }
            if let Item::Real(bone) = next {
                placed[bone] = true;
            }
            order.push(next);
        }
    }
}

/// 把各部位放到引擎要用的编号上，加上定位点后不超过 `most` 根。
pub(crate) fn arrange(
    model: &mut Model,
    grips: &Grips,
    person: bool,
    mount: bool,
    most: usize,
) -> Result<()> {
    let count = model.bones.len();
    let mut skinned = vec![false; count];
    let corners = model.pieces.iter().flat_map(|p| p.triangles.iter());
    for (bone, _) in corners.flatten().flat_map(|c| &c.weights) {
        skinned[*bone] = true;
    }
    let body = Body::new(&model.bones, model.report.size[2]);
    let mut found = Found::default();
    let mut parts = (None, None, None);
    let mut legs = None;
    if person {
        let is_hand = |name: &str, right: bool| {
            let known = plain(name);
            let words = ["hand", "palm", "wrist"];
            side(name) == Some(right) && words.iter().any(|w| known.contains(w))
        };
        let is_head = |name: &str| {
            let name = plain(name);
            let name = name.trim_end_matches(|c: char| c.is_ascii_digit());
            name.ends_with("head")
        };
        parts = (
            body.find(grips.head.as_ref(), is_head)?,
            body.find(grips.left_hand.as_ref(), |n| is_hand(n, false))?,
            body.find(grips.right_hand.as_ref(), |n| is_hand(n, true))?,
        );
        // 根骨骼只能站在 0 号，不能再当 9 号的头
        parts.0 = parts.0.filter(|&b| body.parent(b).is_some());
        if let (Some(head), Some(left), Some(right), false) = (parts.0, parts.1, parts.2, mount) {
            // 头不在双腿上方的是四足动物，前腿也在走路，上下半身不能分开
            let upright = |l: &[usize; 4]| {
                let hips = (body.world[l[0]].1 + body.world[l[2]].1) / 2.;
                let spine = body.world[head].1 - hips;
                spine.z > spine.truncate().length()
            };
            legs = body.legs(&[head, left, right]).filter(upright);
        }
    }
    if person {
        found.bones = model.bones.iter().map(|b| b.name.clone()).collect();
    }
    let label = |b: Option<usize>| b.map(|b| model.bones[b].name.clone());
    found.head = label(parts.0);
    found.left_hand = label(parts.1);
    found.right_hand = label(parts.2);
    if let (Some(left), Some(right)) = (parts.1, parts.2) {
        let across = body.world[right].1 - body.world[left].1;
        let quarter = (across.y.atan2(across.x).to_degrees() / 90.).round();
        found.turn = (quarter != 0.).then_some(-quarter * 90.);
    }
    let hands = [(LEFT, parts.1, false), (RIGHT, parts.2, true)];
    let wanted = |legs: Option<[usize; 4]>, missing: &mut Vec<String>| {
        let mut out: BTreeMap<usize, Item> = BTreeMap::new();
        out.extend(parts.0.map(|b| (HEAD, Item::Real(b))));
        out.extend(
            legs.into_iter()
                .flat_map(|l| LEGS.into_iter().zip(l.map(Item::Real))),
        );
        for (slot, bone, right) in hands {
            let Some(bone) = bone else { continue };
            let points = out.values().filter(|i| matches!(i, Item::Point(_))).count();
            let point = body.hand(bone, right);
            if count + points < most {
                out.insert(slot, Item::Point(point));
            } else {
                // 没有空位时让手自己站在这个编号上，位置差一点，朝向不一定对。根骨骼不能挪开 0 号
                missing.push(point.name.into());
                if body.parent(bone).is_some() {
                    out.insert(slot, Item::Real(bone));
                }
            }
        }
        out
    };
    let queue = Queue {
        body: &body,
        skinned,
        mount,
        least: if mount {
            MOUNT
        } else if person {
            PERSON
        } else {
            0
        },
        most,
    };
    let mut order = None;
    if legs.is_some() {
        order = queue.order(wanted(legs, &mut found.missing));
        found.split = order.is_some();
    }
    if order.is_none() {
        found.missing.clear();
        order = queue.order(wanted(None, &mut found.missing));
    }
    let order = order.context("从根到头或手的骨骼太多，引擎用不了这副骨架当人")?;
    renumber(model, &order)?;
    if person {
        for slot in UPRIGHT {
            reframe(model, slot);
        }
    }
    model.report.bones = model.bones.len();
    model.report.grips = Some(found);
    Ok(())
}

/// 把一根骨骼的局部坐标轴换成 Y 轴向上、Z 轴朝前。皮肤和动作的样子不变。
fn reframe(model: &mut Model, bone: usize) {
    let now = Body::new(&model.bones, 0.).world[bone].0;
    let wanted = DMat3::from_cols(DVec3::NEG_X, DVec3::Z, DVec3::Y);
    let change = (now.inverse() * DQuat::from_mat3(&wanted)).normalize();
    let back = change.inverse();
    let children: Vec<usize> = (0..model.bones.len())
        .filter(|&b| usize::try_from(model.bones[b].parent) == Ok(bone))
        .collect();
    let turn = |b: &Bone| DQuat::from_mat3(&DMat3::from_cols_slice(&b.axes.map(f64::from)));
    let axes = |q: DQuat| DMat3::from_quat(q.normalize()).as_mat3().to_cols_array();
    let own = &mut model.bones[bone];
    own.axes = axes(turn(own) * change);
    for &child in &children {
        let child = &mut model.bones[child];
        child.axes = axes(back * turn(child));
        let at = back * DVec3::from_array(child.position.map(f64::from));
        child.position = at.as_vec3().to_array();
    }
    for (_, turns) in model.motions.iter_mut().flat_map(|m| &mut m.frames) {
        turns[bone] = (turns[bone] * change).normalize();
        for &child in &children {
            turns[child] = (back * turns[child]).normalize();
        }
    }
}

fn renumber(model: &mut Model, order: &[Item]) -> Result<()> {
    let mut table = vec![0; model.bones.len()];
    for (slot, item) in order.iter().enumerate() {
        if let Item::Real(bone) = item {
            table[*bone] = slot;
        }
    }
    let mut old: Vec<Option<Bone>> = model.bones.drain(..).map(Some).collect();
    let bones = order.iter().enumerate().map(|(slot, item)| {
        let added = |name: String, parent: usize, turn: DQuat, at: DVec3| Bone {
            name,
            parent: parent as i32,
            axes: DMat3::from_quat(turn).as_mat3().to_cols_array(),
            position: at.as_vec3().to_array(),
        };
        Ok(match item {
            Item::Real(b) => {
                let mut bone = old[*b].take().context("骨骼重复编号")?;
                if let Ok(parent) = usize::try_from(bone.parent) {
                    bone.parent = table[parent] as i32;
                }
                bone
            }
            Item::Point(p) => added(p.name.into(), table[p.parent], p.turn, p.at),
            Item::Spare => added(format!("spare_{slot}"), 0, DQuat::IDENTITY, DVec3::ZERO),
        })
    });
    model.bones = bones.collect::<Result<_>>()?;
    let corners = model.pieces.iter_mut().flat_map(|p| p.triangles.iter_mut());
    for (bone, _) in corners.flatten().flat_map(|c| &mut c.weights) {
        *bone = table[*bone];
    }
    for (_, turns) in model.motions.iter_mut().flat_map(|m| &mut m.frames) {
        *turns = order
            .iter()
            .map(|item| match item {
                Item::Real(b) => turns[*b],
                Item::Point(p) => p.turn,
                Item::Spare => DQuat::IDENTITY,
            })
            .collect();
    }
    Ok(())
}

#[test]
fn sides_and_parts_are_read_from_common_names() {
    for (name, right) in [
        ("mixamorig:RightHand", Some(true)),
        ("hand.L", Some(false)),
        ("Palm2.R", Some(true)),
        ("b_LeftHand_011", Some(false)),
        ("Bip01 R Hand", Some(true)),
        ("Head", None),
    ] {
        assert_eq!(side(name), right, "{name}");
    }
    assert_eq!(plain("mixamorig:Head"), "head");
    assert_eq!(plain("Armature|b_Head_05"), "bhead05");
}
