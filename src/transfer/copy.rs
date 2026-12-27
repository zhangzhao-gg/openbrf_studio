/*
 * [INPUT]: 选集、编译表和已索引的 BRF
 * [OUTPUT]: 资源依赖、名称分配与物品映射
 * [POS]: 普通复制、完整复制和批量迁移共用逻辑
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::*;
use crate::brf::family;
use crate::warband::{Selection, ids};

impl Work<'_> {
    /// 连同材质、贴图和全部精度一起复制。
    pub(super) fn whole(&self) -> bool {
        matches!(self.req.op, Op::Full | Op::Merge)
    }
    /// 只带上这些物品的模型。
    pub(super) fn copy_items(&mut self, items: &[usize]) -> Result<()> {
        let pick = Pick {
            items: items.to_vec(),
            ..Pick::default()
        };
        self.copy_picked(&pick)
    }
    fn collect(&mut self, p: &Pick) -> Result<BTreeSet<usize>> {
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
        if self.whole() {
            let bases = self.bases();
            let wanted: BTreeSet<_> = ids.iter().map(|&id| bases[id].clone()).collect();
            let all = bases.into_iter().enumerate();
            ids.extend(all.filter(|(_, b)| wanted.contains(b)).map(|(id, _)| id));
        } else {
            ensure!(self.plan.items.is_empty(), "装备和兵种请使用 full")
        }
        Ok(ids)
    }
    pub fn copy(&mut self) -> Result<()> {
        self.copy_picked(&self.req.pick)
    }
    fn copy_picked(&mut self, p: &Pick) -> Result<()> {
        let ids = self.collect(p)?;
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
        let bases = self.bases();
        let mut groups: BTreeMap<(usize, String), Vec<usize>> = BTreeMap::new();
        for id in ids {
            groups.entry(bases[id].clone()).or_default().push(id);
        }
        for ((source, base), ids) in groups {
            self.group(source, &base, &ids)?;
        }
        if self.req.op == Op::Cut {
            self.cut()?;
        }
        Ok(())
    }
    /// 每个网格属于哪个模型。引擎按名称加载时，「名称.」开头的都算它的部件，
    /// 后缀不一定是数字，例如 boots.wrapping。
    fn bases(&self) -> Vec<(usize, String)> {
        let root = |m: &crate::Entry<crate::Mesh>| {
            (m.source, family(&m.record.name).0.to_ascii_lowercase())
        };
        let roots: BTreeSet<_> = self.src.meshes.iter().map(root).collect();
        let base = |m| {
            let (source, name) = root(m);
            let mut heads = name.match_indices('.').map(|(at, _)| &name[..at]);
            let head = heads.find(|h| roots.contains(&(source, (*h).to_owned())));
            (source, head.unwrap_or(&name).to_owned())
        };
        self.src.meshes.iter().map(base).collect()
    }
    fn group(&mut self, s: usize, root: &str, ids: &[usize]) -> Result<()> {
        let mut records = vec![];
        let full = self.whole();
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
        let mut version = self.input(s)?.warband;
        if !version && self.version == Some(true) {
            for r in &mut records {
                r.data = crate::brf::upgrade(&r.data)?;
            }
            version = true;
        }
        let same_move = self.req.op == Op::Cut && self.src.root == self.dst.root;
        let mut prefix = String::new();
        for n in 0..10000 {
            let base = format!("{prefix}{root}");
            let hits = self
                .dst
                .meshes
                .iter()
                .filter(|m| belongs(&m.record.name, &base))
                .collect::<Vec<_>>();
            let inside = self.out.records("mesh").any(|r| belongs(&r.name, &base));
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
                if target.warband == version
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
    /// 目标的效果文件里没有这个着色器用到的技术时，换成效果最接近的原版着色器。
    /// 缺少技术的模型在游戏里会发光，也不跟着骨骼动。
    fn stand_in(&mut self, name: &str, material: &Record) -> Result<Option<String>> {
        const SKIN: u32 = 0x8000_0000;
        const BUMP: u32 = 0x4000_0000;
        if self.dst.root.join(ids::FILE).is_file() {
            // 内容包保留原样，合并到模组时再判断
            return Ok(None);
        }
        let Some(effects) = self.effects()? else {
            return Ok(None);
        };
        let has = |technique: &str| {
            let mut word = technique.as_bytes().to_vec();
            word.push(0);
            effects
                .iter()
                .any(|e| e.windows(word.len()).any(|w| w == word))
        };
        let Some((technique, flags, fallbacks)) = self.technique(name)? else {
            return Ok(None);
        };
        if technique == "none" || has(&technique) {
            return Ok(None);
        }
        for fallback in fallbacks {
            let stock = self.dst.shaders.iter();
            let stock = stock
                .clone()
                .any(|s| s.record.name.eq_ignore_ascii_case(&fallback));
            if let Some((technique, other, _)) = self.technique(&fallback)?
                && stock
                && other & (SKIN | BUMP) == flags & (SKIN | BUMP)
                && has(&technique)
            {
                return Ok(Some(self.swapped(name, &fallback)));
            }
        }
        let shiny = !none(&material.field(5)?);
        let new = match (flags & SKIN != 0, flags & BUMP != 0, shiny) {
            (true, true, true) => "specular_shader_skin_bump_high",
            (true, true, false) => "nospecular_shader_skin_bump_high",
            (true, false, true) => "specular_shader_skin",
            (true, false, false) => "skeleton_shader",
            (false, true, true) => "specular_shader_noskin_bump_high",
            (false, true, false) => "nospecular_shader_noskin_bump_high",
            (false, false, true) => "specular_shader",
            (false, false, false) => "agent_shader",
        };
        Ok(Some(self.swapped(name, new)))
    }
    fn swapped(&mut self, old: &str, new: &str) -> String {
        self.plan.warnings.insert(format!(
            "目标的效果文件不支持着色器 {old}，换成原版的 {new}，外观会略有不同"
        ));
        new.to_owned()
    }
    /// 着色器用到的技术、标志和回退着色器。先查来源，再查目标。
    fn technique(&mut self, name: &str) -> Result<Option<(String, u32, Vec<String>)>> {
        let find = |c: &Catalog| {
            let mut all = c.shaders.iter();
            let found = all.find(|e| e.record.name.eq_ignore_ascii_case(name));
            found.map(|e| (e.source, e.record.fallbacks.clone()))
        };
        let (record, fallbacks) = if let Some((source, fallbacks)) = find(self.src) {
            (self.input(source)?.one("shader", name)?.clone(), fallbacks)
        } else if let Some((source, fallbacks)) = find(self.dst) {
            (
                read(self.dst, source)?.one("shader", name)?.clone(),
                fallbacks,
            )
        } else {
            return Ok(None);
        };
        let word = |at: usize| {
            record
                .data
                .get(at..at + 4)
                .map(|b| [b[0], b[1], b[2], b[3]])
        };
        let flags = u32::from_le_bytes(word(0).context("着色器记录不完整")?);
        let size = u32::from_le_bytes(word(8).context("着色器记录不完整")?) as usize;
        let text = record.data.get(12..12 + size).context("着色器记录不完整")?;
        let text = String::from_utf8_lossy(text)
            .trim_end_matches('\0')
            .to_owned();
        Ok(Some((text, flags, fallbacks)))
    }
    /// 目标会用到的效果文件。模组自带时只用模组的，都没有时返回 None。
    fn effects(&mut self) -> Result<Option<std::rc::Rc<Vec<Vec<u8>>>>> {
        if self.effects.is_none() {
            let mut found = vec![];
            for folder in [Some(&self.dst.root), self.dst.game.as_ref()]
                .into_iter()
                .flatten()
            {
                let Ok(files) = fs::read_dir(folder) else {
                    continue;
                };
                for file in files.filter_map(|f| Some(f.ok()?.path())) {
                    let name = crate::filename(&file).to_ascii_lowercase();
                    if name.starts_with("mb") && name.ends_with(".fxo") {
                        found.push(fs::read(file)?);
                    }
                }
                if !found.is_empty() {
                    break;
                }
            }
            self.effects = Some(std::rc::Rc::new(found));
        }
        Ok(self.effects.clone().filter(|e| !e.is_empty()))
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
        if self.whole() {
            let shader = r.field(0)?;
            match self.stand_in(&shader, &r)? {
                Some(new) => r.set(0, &new)?,
                None => self.shader(&shader)?,
            }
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
            if !self.whole() {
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

/// 是不是这个模型的网格或部件。
fn belongs(name: &str, base: &str) -> bool {
    let head = name.get(..base.len());
    head.is_some_and(|h| h.eq_ignore_ascii_case(base))
        && matches!(name.as_bytes().get(base.len()), None | Some(b'.'))
}
