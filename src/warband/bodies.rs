/*
 * [INPUT]: 骨架初始姿势、皮肤权重和已有的 skeleton_bodies.xml
 * [OUTPUT]: 每根骨骼的受击胶囊，以及只改动一副骨架的 XML
 * [POS]: 受击范围的读写与自动拟合。引擎按顺序对应骨骼，名称只供人看
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{Bone, Catalog};
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Vec3};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt::Write};

/// 骨骼局部坐标里的胶囊，单位米。
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Capsule {
    pub from: [f32; 3],
    pub to: [f32; 3],
    pub radius: f32,
}

/// 受击范围文件，模组没有时用本体的一份。
pub(crate) const FILE: &str = "Data/skeleton_bodies.xml";

/// 一副骨架正在生效的受击范围。
#[derive(Clone, PartialEq, Debug)]
pub struct Bodies {
    /// 写在模组里。为假时来自本体，修改时先复制到模组。
    pub own: bool,
    /// 按骨骼顺序排列，不受击的骨骼为空。
    pub capsules: Vec<Option<Capsule>>,
}

impl Catalog {
    /// 文件里没有这副骨架时为空。
    pub fn bodies(&self, skeleton: &str) -> Result<Option<Bodies>> {
        let own = Some(self.root.join(FILE)).filter(|p| p.is_file());
        let base = self.game.as_ref().map(|g| g.join(FILE));
        let from_module = own.is_some();
        let Some(path) = own.or(base).filter(|p| p.is_file()) else {
            return Ok(None);
        };
        let text = std::fs::read_to_string(path)?;
        Ok(read(&text, skeleton).map(|capsules| Bodies {
            own: from_module,
            capsules,
        }))
    }
}

/// 各骨骼在模型空间的初始变换。
pub(crate) fn rest(bones: &[Bone]) -> Vec<Mat4> {
    let mut out: Vec<Mat4> = vec![];
    for bone in bones {
        let turn = Mat3::from_cols_array(&bone.axes);
        let local = Mat4::from_cols(
            turn.x_axis.extend(0.),
            turn.y_axis.extend(0.),
            turn.z_axis.extend(0.),
            Vec3::from(bone.position).extend(1.),
        );
        let parent = usize::try_from(bone.parent).ok();
        let base = parent.and_then(|p| out.get(p)).copied();
        out.push(base.unwrap_or(Mat4::IDENTITY) * local);
    }
    out
}

/// 按每根骨骼主要带动的皮肤拟合胶囊。`skin` 是顶点位置和影响最大的骨骼。
pub(crate) fn fit(bones: &[Bone], skin: &[(Vec3, usize)]) -> Vec<Option<Capsule>> {
    let rest = rest(bones);
    let mut clouds: Vec<Vec<Vec3>> = vec![vec![]; bones.len()];
    for (point, bone) in skin {
        clouds[*bone].push(rest[*bone].inverse().transform_point3(*point));
    }
    clouds.iter().map(|cloud| capsule(cloud)).collect()
}

fn capsule(cloud: &[Vec3]) -> Option<Capsule> {
    // 少量顶点多半是权重涂抹的边缘，不单独受击
    if cloud.len() < 6 {
        return None;
    }
    let centre = cloud.iter().sum::<Vec3>() / cloud.len() as f32;
    let mut spread = Mat3::ZERO;
    for point in cloud {
        let d = *point - centre;
        spread += Mat3::from_cols(d * d.x, d * d.y, d * d.z);
    }
    // 幂迭代求点云最长的方向
    let mut axis = Vec3::new(0.3, 1., 0.2);
    for _ in 0..32 {
        axis = (spread * axis).normalize_or(axis);
    }
    let rank = |mut values: Vec<f32>, part: f32| {
        values.sort_by(f32::total_cmp);
        values[((values.len() - 1) as f32 * part).round() as usize]
    };
    let along: Vec<f32> = cloud.iter().map(|p| (*p - centre).dot(axis)).collect();
    let away = cloud
        .iter()
        .map(|p| (*p - centre).reject_from(axis).length());
    let radius = rank(away.collect(), 0.6);
    let (low, high) = (rank(along.clone(), 0.02), rank(along, 0.98));
    let radius = radius.min((high - low) / 2.).max(0.01);
    if high - low < 0.02 {
        return None;
    }
    // 半球也算长度，两端各收回一个半径
    let (a, b) = (low + radius, high - radius);
    let (a, b) = if a < b {
        (a, b)
    } else {
        ((a + b) / 2., (a + b) / 2.)
    };
    Some(Capsule {
        from: (centre + axis * a).to_array(),
        to: (centre + axis * b).to_array(),
        radius,
    })
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
}

fn shape(c: &Capsule) -> Result<String> {
    let numbers = c.from.iter().chain(&c.to).chain([&c.radius]);
    ensure!(
        numbers.clone().all(|v| v.is_finite()) && c.radius > 0.,
        "受击范围需要有效的坐标和大于 0 的半径"
    );
    let mut out = format!("<body type=\"capsule\" radius=\"{:.4}\"", c.radius);
    for (axis, (a, b)) in ["x", "y", "z"].iter().zip(c.from.iter().zip(c.to)) {
        write!(out, " pos_{axis}=\"{a:.4}\" pos2_{axis}=\"{b:.4}\"")?;
    }
    out.push_str("/>");
    Ok(out)
}

/// 一副骨架的 XML。关节方向取骨骼在模型空间的走向，倒地时按它限制摆动。
fn element(name: &str, bones: &[Bone], capsules: &[Option<Capsule>]) -> Result<String> {
    let rest = rest(bones);
    let mut out = format!("  <Skeleton name=\"{}\">\n    <Bones>\n", escape(name));
    for (i, (bone, capsule)) in bones.iter().zip(capsules).enumerate() {
        let label = escape(&bone.name);
        let Some(c) = capsule else {
            writeln!(out, "      <Bone name=\"{label}\"></Bone>")?;
            continue;
        };
        let (from, to) = (Vec3::from(c.from), Vec3::from(c.to));
        let length = from.distance(to);
        let volume = std::f32::consts::PI * c.radius.powi(2) * (length + c.radius * 4. / 3.);
        let mass = (volume * 1000.).max(1.);
        write!(out, "      <Bone name=\"{label}\" bone_mass=\"{mass:.1}\"")?;
        if bone.parent >= 0 {
            let middle = rest[i].transform_point3((from + to) / 2.);
            let reach = middle - rest[i].w_axis.truncate();
            let socket = reach.normalize_or(Vec3::Z);
            let plane = socket.any_orthonormal_vector();
            for (kind, v) in [("plane", plane), ("socket", socket)] {
                for (axis, value) in ["x", "y", "z"].iter().zip(v.to_array()) {
                    if value.abs() > 0.01 {
                        write!(out, " {kind}_dir_{axis}=\"{value:.3}\"")?;
                    }
                }
            }
            out.push_str(
                " bone_twist_limit_min=\"20\" bone_plane_min=\"-25\" bone_plane_max=\"25\" bone_cone_min=\"-30\" bone_cone_max=\"30\"",
            );
        }
        writeln!(out, "><Bodies>{}</Bodies></Bone>", shape(c)?)?;
    }
    out.push_str("    </Bones>\n  </Skeleton>\n");
    Ok(out)
}

/// 某副骨架在文本里的范围，含首尾标签。跳过注释。
fn find(text: &str, name: &str) -> Option<std::ops::Range<usize>> {
    let mut at = 0;
    while let Some(offset) = text[at..].find('<') {
        let start = at + offset;
        let rest = &text[start..];
        if rest.starts_with("<!--") {
            at = start + rest.find("-->")? + 3;
            continue;
        }
        let end = start + rest.find('>')? + 1;
        let tag = &text[start..end];
        if tag.starts_with("<Skeleton ") {
            let close = end + text[end..].find("</Skeleton>")? + "</Skeleton>".len();
            if attribute(tag, "name").is_some_and(|n| n.eq_ignore_ascii_case(name)) {
                return Some(start..close);
            }
            at = close;
        } else {
            at = end;
        }
    }
    None
}

fn attribute<'a>(tag: &'a str, key: &str) -> Option<&'a str> {
    tag.match_indices(key).find_map(|(i, _)| {
        let before = tag[..i].chars().next_back()?;
        let value = tag[i + key.len()..]
            .trim_start()
            .strip_prefix('=')?
            .trim_start();
        let quote = value.chars().next().filter(|c| "\"'".contains(*c))?;
        before
            .is_whitespace()
            .then(|| value[1..].split(quote).next())?
    })
}

/// 读出一副骨架的胶囊，按骨骼顺序排列。每根骨骼取第一个参与受击的胶囊。
pub(crate) fn read(text: &str, name: &str) -> Option<Vec<Option<Capsule>>> {
    let body = &text[find(text, name)?];
    let mut out = vec![];
    let mut at = 0;
    while let Some(offset) = body[at..].find('<') {
        let start = at + offset;
        if body[start..].starts_with("<!--") {
            at = start + body[start..].find("-->")? + 3;
            continue;
        }
        let end = start + body[start..].find('>')? + 1;
        let tag = &body[start..end];
        if tag.starts_with("<Bone ") {
            out.push(None);
        } else if tag.starts_with("<body ")
            && attribute(tag, "type") == Some("capsule")
            && attribute(tag, "for_ragdoll_only") != Some("1")
        {
            let n = |key: &str| {
                let value = attribute(tag, key).and_then(|v| v.trim().parse().ok());
                value.unwrap_or(0.)
            };
            if let Some(slot @ None) = out.last_mut() {
                *slot = Some(Capsule {
                    from: ["pos_x", "pos_y", "pos_z"].map(n),
                    to: ["pos2_x", "pos2_y", "pos2_z"].map(n),
                    radius: n("radius"),
                });
            }
        }
        at = end;
    }
    Some(out)
}

/// 只改一副骨架里指定骨骼的胶囊，倒地限制等其他属性保持原样。值为 None 时去掉受击范围。
pub(crate) fn edit(
    text: &str,
    name: &str,
    changes: &BTreeMap<usize, Option<Capsule>>,
) -> Result<String> {
    let range = find(text, name).with_context(|| format!("没有骨架 {name} 的受击范围"))?;
    let mut out = text[..range.start].to_owned();
    let body = &text[range.clone()];
    let (mut at, mut kept, mut bone, mut done) = (0, 0, None::<usize>, false);
    let mut seen = 0;
    while let Some(offset) = body[at..].find('<') {
        let start = at + offset;
        if body[start..].starts_with("<!--") {
            let end = body[start..].find("-->").context("注释没有结束")?;
            at = start + end + 3;
            continue;
        }
        let end = start + body[start..].find('>').context("标签没有结束")? + 1;
        let tag = &body[start..end];
        at = end;
        if tag.starts_with("<Bone ") {
            (bone, done) = (Some(bone.map_or(0, |b| b + 1)), false);
        }
        let Some(change) = bone.and_then(|b| changes.get(&b)) else {
            continue;
        };
        let hit = tag.starts_with("<body ") && attribute(tag, "for_ragdoll_only") != Some("1");
        if hit && !done {
            out.push_str(&body[kept..start]);
            if let Some(c) = change {
                out.push_str(&shape(c)?);
            }
            // 省略写法 <body …/> 之外还有 <body …></body>
            let tail = &body[end..];
            let close = "</body>";
            let paired = !tag.ends_with("/>") && tail.trim_start().starts_with(close);
            kept = if paired {
                end + tail.find(close).unwrap_or(0) + close.len()
            } else {
                end
            };
            (done, seen) = (true, seen + 1);
        } else if (tag == "</Bone>" || tag.starts_with("<Bone ") && tag.ends_with("/>")) && !done {
            if let Some(c) = change {
                let closed = tag != "</Bone>";
                out.push_str(&body[kept..if closed { end - 2 } else { start }]);
                let open = if closed { ">" } else { "" };
                write!(out, "{open}<Bodies>{}</Bodies></Bone>", shape(c)?)?;
                kept = end;
            }
            (done, seen) = (true, seen + 1);
        }
    }
    ensure!(
        seen == changes.len(),
        "骨架 {name} 的骨骼数与受击范围文件不同"
    );
    out.push_str(&body[kept..]);
    out.push_str(&text[range.end..]);
    Ok(out)
}

/// 替换同名骨架或加在末尾，其余内容逐字节不变。
pub(crate) fn put(
    text: &str,
    name: &str,
    bones: &[Bone],
    capsules: &[Option<Capsule>],
) -> Result<String> {
    ensure!(bones.len() == capsules.len(), "受击范围与骨骼数量不同");
    let new = element(name, bones, capsules)?;
    let ending = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let new = new.replace('\n', ending);
    if let Some(range) = find(text, name) {
        let mut out = text.to_owned();
        out.replace_range(range, new.trim());
        return Ok(out);
    }
    let end = text
        .rfind("</Skeletons>")
        .context("skeleton_bodies.xml 缺少 </Skeletons>")?;
    let mut out = text[..end].to_owned();
    out.push_str(&new);
    out.push_str(&text[end..]);
    Ok(out)
}
