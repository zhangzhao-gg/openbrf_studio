/*
 * [INPUT]: 选集、编译表和已索引的 BRF
 * [OUTPUT]: 资源依赖、名称分配与物品映射
 * [POS]: 普通复制、完整复制和批量迁移共用逻辑
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::*;
use crate::brf::family;
use crate::warband::Selection;

impl Work<'_> {
    fn collect(&mut self) -> Result<BTreeSet<usize>> {
        let p = &self.req.pick;
        let mut ids = p.meshes.iter().copied().collect::<BTreeSet<_>>();
        let mut items = p.items.clone();
        if let Some(id) = p.troop {
            let t = self.src.roster.troops.get(id).context("兵种编号无效")?;
            self.plan.troop = Some(
                json!({"index":t.index,"id":t.id,"inventory":t.inventory,"guaranteed":t.guaranteed}),
            );
            if items.is_empty() {
                items.clone_from(&t.inventory)
            }
        }
        for id in items {
            let item = self.src.roster.items.get(id).context("物品编号无效")?;
            ensure!(!item.models.is_empty(), "{} 未声明模型", item.name);
            for m in &item.models {
                ensure!(!m.parts.is_empty(), "{} 缺少模型 {}", item.name, m.name);
                ids.extend(&m.parts);
            }
            if matches!(item.slot, "hands" | "feet")
                && item.flags & 0xf00 != 0xf00
                && let Some(m) = item.model("default")
                && m.name.to_ascii_lowercase().ends_with('l')
            {
                let right = format!("{}R", &m.name[..m.name.len() - 1]);
                ensure!(
                    !self.src.roster.mesh_parts(&right).is_empty(),
                    "缺少成对模型 {right}"
                );
            }
            let outfit = self.src.outfit(&Selection {
                item: Some(id),
                ..Default::default()
            })?;
            ids.extend(
                outfit
                    .parts
                    .iter()
                    .filter(|p| p.item == Some(id))
                    .map(|p| p.mesh),
            );
            self.plan.items.push(json!(item));
        }
        for &id in &ids {
            ensure!(id < self.src.meshes.len(), "网格编号无效 {id}")
        }
        if self.req.op == Op::Full {
            for f in self.src.mesh_families() {
                let all = f.levels.iter().flat_map(|l| l.parts.iter().map(|p| p.1));
                if all.clone().any(|id| ids.contains(&id)) {
                    ids.extend(all);
                }
            }
        } else {
            ensure!(self.plan.items.is_empty(), "装备和兵种请使用 full")
        }
        Ok(ids)
    }
    pub fn copy(&mut self) -> Result<()> {
        let p = &self.req.pick;
        let ids = self.collect()?;
        ensure!(
            !ids.is_empty() || !p.materials.is_empty() || !p.textures.is_empty(),
            "请选择资源"
        );
        let mats = self.src.materials().collect::<Vec<_>>();
        for &id in &p.textures {
            let t = self.src.images.get(id).context("贴图编号无效")?;
            self.texture(&t.name, t.source, Some(id))?;
        }
        for &id in &p.materials {
            let m = mats.get(id).context("材质编号无效")?;
            self.material(m)?;
        }
        let mut groups: BTreeMap<(usize, String), Vec<usize>> = BTreeMap::new();
        for id in ids {
            let e = &self.src.meshes[id];
            groups
                .entry((e.source, family(&e.record.name).0.to_ascii_lowercase()))
                .or_default()
                .push(id);
        }
        for ((source, _), ids) in groups {
            self.group(source, &ids)?;
        }
        if self.req.op == Op::Cut {
            self.cut()?;
        }
        Ok(())
    }
    fn group(&mut self, s: usize, ids: &[usize]) -> Result<()> {
        let mut records = vec![];
        let full = self.req.op == Op::Full;
        for &id in ids {
            let m = &self.src.meshes[id].record;
            let mut r = self.input(s)?.one("mesh", &m.name)?.clone();
            if full && !none(&m.material) {
                let defs = self
                    .src
                    .materials
                    .get(&m.material.to_ascii_lowercase())
                    .with_context(|| format!("{} 缺少材质 {}", m.name, m.material))?;
                let chosen = crate::preferred(defs, s, &m.material).unwrap_or(0);
                let def = &defs[chosen];
                if defs.len() > 1 {
                    self.plan.warnings.insert(format!(
                        "材质 {} 有 {} 个候选，按预览选用 {}",
                        m.material,
                        defs.len(),
                        self.src.summary.archives[def.source].file
                    ));
                }
                r.set(0, &self.material(def)?)?;
            } else if !none(&m.material)
                && !self
                    .dst
                    .materials
                    .contains_key(&m.material.to_ascii_lowercase())
            {
                self.plan
                    .warnings
                    .insert(format!("目标未找到材质 {}，可改用完整复制", m.material));
            }
            records.push(r);
        }
        let root = family(&records[0].name).0.to_string();
        let same_move = self.req.op == Op::Cut && self.src.root == self.dst.root;
        let mut prefix = String::new();
        for n in 0..10000 {
            let base = format!("{prefix}{root}");
            let hits = self
                .dst
                .meshes
                .iter()
                .filter(|m| family(&m.record.name).0.eq_ignore_ascii_case(&base))
                .collect::<Vec<_>>();
            let inside = self
                .out
                .records("mesh")
                .any(|r| family(&r.name).0.eq_ignore_ascii_case(&base));
            if same_move {
                ensure!(
                    !inside && hits.iter().all(|m| m.source == s),
                    "目标或其他包存在同名模型组，不能直接剪切"
                )
            }
            if (hits.is_empty() && !inside) || same_move {
                break;
            }
            if full
                && hits.len() == records.len()
                && hits.iter().all(|m| m.source == hits[0].source)
            {
                let target = read(self.dst, hits[0].source)?;
                let ver = self.input(s)?.warband;
                if target.warband == ver
                    && records.iter().all(|r| {
                        target
                            .one("mesh", &format!("{prefix}{}", r.name))
                            .is_ok_and(|other| other.data == r.data)
                    })
                {
                    for r in records {
                        self.map("mesh", &r.name, &format!("{prefix}{}", r.name), "reuse");
                    }
                    return Ok(());
                }
            }
            ensure!(n < 9999, "无法分配模型名称");
            prefix = format!("studio{}_", n + 1);
        }
        let version = self.input(s)?.warband;
        ensure!(
            self.version.is_none_or(|v| v == version),
            "模型 {} 与目标 BRF 版本不同，请分开新建资源包",
            root
        );
        self.version = Some(version);
        self.out.warband = version;
        for mut r in records {
            let new = format!("{prefix}{}", r.name);
            valid(&new)?;
            self.map("mesh", &r.name, &new, "insert");
            if let Some(line) = self.plan.mapping.last_mut() {
                line["archive"] = json!(self.src.summary.archives[s].file);
                line["material"] = json!(r.field(0)?);
            }
            r.rename(&new);
            self.out.insert("mesh", r);
        }
        Ok(())
    }
    fn shader(&mut self, name: &str) -> Result<()> {
        let mut queue = vec![name.to_owned()];
        while let Some(name) = queue.pop() {
            if none(&name) || !self.shaders.insert(name.to_ascii_lowercase()) {
                continue;
            }
            let find =
                |e: &&crate::Entry<crate::brf::Shader>| e.record.name.eq_ignore_ascii_case(&name);
            let existing = self.dst.shaders.iter().find(find);
            let Some(source) = self.src.shaders.iter().find(find) else {
                if existing.is_none() {
                    self.plan
                        .warnings
                        .insert(format!("未找到着色器 {name}，请检查目标游戏着色器"));
                }
                continue;
            };
            queue.extend(source.record.fallbacks.iter().cloned());
            if let Some(e) = existing {
                ensure!(
                    e.record.hash == source.record.hash,
                    "着色器 {name} 同名但定义不同，请核实目标着色器"
                );
                continue;
            }
            let r = self.input(source.source)?.one("shader", &name)?.clone();
            self.out.insert("shader", r);
            self.map("shader", &name, &name, "insert");
            self.plan
                .warnings
                .insert("已带上 BRF 着色器定义，外部效果文件需在目标游戏中核实".into());
        }
        Ok(())
    }
    fn material(&mut self, entry: &crate::Entry<crate::Material>) -> Result<String> {
        let s = entry.source;
        let name = entry.record.name.as_str();
        let offset = entry.record.map_bytes[0].start;
        let key = (s, offset);
        if let Some(m) = self.materials.get(&key) {
            return Ok(m.clone());
        }
        let rank = self.src.materials[&name.to_ascii_lowercase()]
            .iter()
            .filter(|e| {
                e.source == s && e.record.name == name && e.record.map_bytes[0].start < offset
            })
            .count();
        let mut r = self
            .input(s)?
            .records("material")
            .filter(|r| r.name == name)
            .nth(rank)
            .context("缺少材质记录")?
            .clone();
        if self.req.op == Op::Full {
            self.shader(&r.field(0)?)?;
            for slot in 1..=5 {
                let map = r.field(slot)?;
                if none(&map) {
                    continue;
                }
                let target = self.texture(&map, Some(s), None)?;
                if crate::key(&target) != crate::key(&map) {
                    let v = if map.to_ascii_lowercase().ends_with(".dds") {
                        format!("{target}.dds")
                    } else {
                        target
                    };
                    r.set(slot, &v)?;
                }
            }
        }
        let result = self.named("material", r)?;
        if let Some(line) = self.plan.mapping.last_mut() {
            line["archive"] = json!(self.src.summary.archives[s].file);
        }
        self.materials.insert(key, result.clone());
        Ok(result)
    }
    pub(super) fn named(&mut self, kind: &str, mut r: Record) -> Result<String> {
        for n in 0..10000 {
            let name = if n == 0 {
                r.name.clone()
            } else {
                format!("studio{n}_{}", r.name)
            };
            valid(&name)?;
            let current = self
                .out
                .records(kind)
                .find(|v| v.name.eq_ignore_ascii_case(&name));
            let defs = self
                .dst
                .materials
                .get(&name.to_ascii_lowercase())
                .filter(|_| kind == "material");
            let moving = self.req.op == Op::Cut && self.src.root == self.dst.root;
            if current.is_none() && (defs.is_none() || moving) {
                self.map(kind, &r.name, &name, "insert");
                r.rename(&name);
                self.out.insert(kind, r);
                return Ok(name);
            }
            if self.req.op != Op::Full {
                continue;
            }
            let same = if let Some(found) = current {
                found.data == r.data
            } else if let Some([def]) = defs.map(Vec::as_slice) {
                read(self.dst, def.source)?.one(kind, &name)?.data == r.data
            } else {
                false
            };
            if same {
                self.map(kind, &r.name, &name, "reuse");
                return Ok(name);
            }
        }
        bail!("无法分配资源名")
    }
}
