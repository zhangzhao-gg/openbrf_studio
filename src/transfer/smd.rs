/*
 * [INPUT]: 蒙皮模型或骨骼动画的 SMD、目标骨架与可选材质
 * [OUTPUT]: 按材质分件的网格记录，或一条动画记录
 * [POS]: SMD 骨骼按名称对应到目标骨架，不依赖文件里的编号
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{shape::Shape, *};
use crate::{
    Skeleton,
    smd::{Corner, Joint, STATIC, Smd, rest},
};

/// 三维软件常给材质名加上路径或图片扩展名。
fn material(name: &str) -> &str {
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match name.rsplit_once('.') {
        Some((stem, "bmp" | "tga" | "dds" | "png" | "vmt")) => stem,
        _ => name,
    }
}

/// 文件中每根骨骼在骨架里的编号。
fn numbering(smd: &Smd, skeleton: &Skeleton) -> Vec<Option<usize>> {
    let find = |name: &str| {
        let mut bones = skeleton.bones.iter();
        bones.position(|b| b.name.eq_ignore_ascii_case(name))
    };
    smd.bones.iter().map(|(name, _)| find(name)).collect()
}

impl Work<'_> {
    /// 能容纳全部 `used` 骨骼的骨架，优先取骨骼重合最多的。
    fn skeleton(&mut self, smd: &Smd, used: &BTreeSet<usize>) -> Result<Vec<Option<usize>>> {
        let mut fits = vec![];
        let mut closest: Option<Vec<&str>> = None;
        for s in &self.dst.skeletons {
            let wanted = self.req.skeleton.as_deref();
            if wanted.is_some_and(|w| !w.eq_ignore_ascii_case(&s.record.name)) {
                continue;
            }
            let ids = numbering(smd, &s.record);
            let missing = used.iter().filter(|&&b| ids[b].is_none());
            let missing: Vec<_> = missing.map(|&b| smd.bones[b].0.as_str()).collect();
            if missing.is_empty() {
                let shared = ids.iter().flatten().count();
                fits.push((shared, &s.record.name, ids));
            } else if closest.as_ref().is_none_or(|c| missing.len() < c.len()) {
                closest = Some(missing);
            }
        }
        let Some(best) = fits.iter().map(|f| f.0).max() else {
            match (closest, &self.req.skeleton) {
                (Some(names), _) => bail!("目标骨架没有骨骼 {}", names.join("、")),
                (None, Some(name)) => bail!("找不到骨架 {name}"),
                (None, None) => bail!("目标没有骨架，请指定含 CommonRes 的本体目录"),
            }
        };
        fits.retain(|f| f.0 == best);
        let (_, name, ids) = &fits[0];
        if let Some((_, other, _)) = fits.iter().find(|f| f.2 != *ids) {
            bail!("骨架 {name} 和 {other} 的骨骼编号不同，请用 skeleton 指定");
        }
        self.plan
            .warnings
            .insert(format!("骨骼按名称对应到骨架 {name}"));
        let target = self.dst.skeletons.iter().find(|s| s.record.name == **name);
        let bones = &target.context("骨架已改变")?.record.bones;
        let (_, joints) = smd.poses.first().context("SMD 没有骨架姿势")?;
        let moved = ids.iter().zip(joints).find_map(|(id, joint)| {
            let bone = &bones[(*id)?];
            let rest = rest(bone);
            // 绑定时的姿势不同，蒙皮和动作都会偏移
            let turned = rest.turn.angle_between(joint.turn) > 0.03;
            let shifted = rest.position.distance(joint.position) > 0.005;
            (turned || shifted).then_some(&bone.name)
        });
        if let Some(bone) = moved {
            self.plan.warnings.insert(format!(
                "文件的初始姿势与骨架 {name} 不同，从骨骼 {bone} 开始，模型或动作可能错位"
            ));
        }
        Ok(ids.clone())
    }

    pub fn smd(&mut self) -> Result<()> {
        let file = self.req.file.as_ref().context("请提供 SMD 文件")?;
        let known = file.extension();
        ensure!(
            known.is_some_and(|e| e.eq_ignore_ascii_case("smd")),
            "请选择 .smd 文件"
        );
        let name = self.req.name.as_deref().context("需要资源名称")?;
        valid(name)?;
        let smd = Smd::parse(&String::from_utf8_lossy(&fs::read(file)?))?;
        if smd.triangles.is_empty() {
            self.motion(name, &smd)
        } else {
            self.model(name, &smd)
        }
    }

    fn model(&mut self, name: &str, smd: &Smd) -> Result<()> {
        let corners = || smd.triangles.iter().flat_map(|(_, corners)| corners);
        let used: BTreeSet<usize> = corners().flat_map(|c| &c.weights).map(|w| w.0).collect();
        let still = smd.bones.len() == 1 && smd.bones[0].0.eq_ignore_ascii_case(STATIC);
        let ids = if still {
            vec![None]
        } else {
            self.skeleton(smd, &used)?
        };
        // 一个 BRF 网格只有一种材质，多材质的模型拆成分件
        let mut parts: Vec<(String, Shape)> = vec![];
        for (label, corners) in &smd.triangles {
            let chosen = self.req.material.as_deref().unwrap_or(material(label));
            let at = parts.iter().position(|(m, _)| m == chosen);
            let at = at.unwrap_or_else(|| {
                parts.push((chosen.to_owned(), Shape::default()));
                parts.len() - 1
            });
            let shape = &mut parts[at].1;
            shape.triangle(corners.each_ref().map(|c| renumber(c, &ids)));
        }
        let unknown = parts.iter().map(|p| p.0.as_str());
        let unknown: Vec<_> = unknown
            .filter(|m| !self.dst.materials.contains_key(&m.to_ascii_lowercase()))
            .collect();
        ensure!(
            unknown.is_empty(),
            "目标没有材质 {}，请先新建材质或指定已有材质",
            unknown.join("、")
        );
        let single = parts.len() == 1;
        for (i, (material, shape)) in parts.into_iter().enumerate() {
            let part = if single {
                name.to_owned()
            } else {
                format!("{name}.{}", i + 1)
            };
            let mut meshes = self.dst.meshes.iter();
            ensure!(
                !meshes.any(|m| m.record.name.eq_ignore_ascii_case(&part)),
                "模型重名 {part}"
            );
            let bytes = shape.encode(&material, self.out.warband)?;
            self.out.insert("mesh", Record::new(&part, bytes));
            self.map("mesh", "", &part, "insert");
        }
        self.plan
            .warnings
            .insert("SMD 不含顶点颜色和形变帧，导入后顶点为白色".into());
        Ok(())
    }

    fn motion(&mut self, name: &str, smd: &Smd) -> Result<()> {
        let mut existing = self.dst.animations.iter();
        ensure!(
            !existing.any(|a| a.record.name.eq_ignore_ascii_case(name)),
            "动画重名 {name}"
        );
        ensure!(
            smd.poses.len() > 1,
            "SMD 没有模型，也没有初始姿势以外的动画帧"
        );
        // 辅助骨骼可以没有对应，目标骨架的每根骨骼都要有动画
        let ids = self.skeleton(smd, &BTreeSet::new())?;
        let count = ids.iter().flatten().max().map_or(0, |m| m + 1);
        let mut source = vec![None; count];
        for (from, to) in ids.iter().enumerate() {
            if let Some(to) = to {
                source[*to] = Some(from);
            }
        }
        let source = source.into_iter().collect::<Option<Vec<usize>>>();
        let source = source.context("SMD 缺少目标骨架的部分骨骼")?;
        let mut fits = self.dst.skeletons.iter().map(|s| s.record.bones.len());
        ensure!(fits.any(|n| n == count), "SMD 缺少目标骨架的部分骨骼");
        let root = source
            .iter()
            .position(|&b| smd.bones[b].1 < 0)
            .context("SMD 没有根骨骼")?;
        let (first, frames) = smd.poses.split_first().context("SMD 没有动画帧")?;
        let start = first.1[source[root]].position;
        let mut out = u32::try_from(count)?.to_le_bytes().to_vec();
        let total = u32::try_from(frames.len())?.to_le_bytes();
        let mut table = |values: &dyn Fn(&[Joint]) -> Vec<f32>| {
            out.extend(total);
            for (time, joints) in frames {
                // 初始姿势占用时间 0，动画从 1 开始
                out.extend((time - 1).to_le_bytes());
                out.extend(values(joints).into_iter().flat_map(f32::to_le_bytes));
            }
        };
        for &bone in &source {
            table(&|joints| joints[bone].turn.as_quat().to_array().to_vec());
        }
        let bone = source[root];
        table(&|joints| {
            (joints[bone].position - start)
                .as_vec3()
                .to_array()
                .to_vec()
        });
        self.out.insert("skeleton_anim", Record::new(name, out));
        self.map("animation", "", name, "insert");
        self.plan
            .warnings
            .insert("只写入动画。要在游戏中使用，还需在动作表中引用它".into());
        Ok(())
    }
}

/// 换成目标骨架的骨骼编号。静态模型不带权重。
fn renumber(corner: &Corner, ids: &[Option<usize>]) -> Corner {
    let links = corner.weights.iter();
    Corner {
        weights: links
            .filter_map(|&(bone, weight)| Some((ids[bone]?, weight)))
            .collect(),
        ..corner.clone()
    }
}
