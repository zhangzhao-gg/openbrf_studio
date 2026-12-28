/*
 * [INPUT]: 单条资源、材质参数和跨包引用
 * [OUTPUT]: 材质新建与参数修改，改名、删除、剪切
 * [POS]: 处理源记录及引用关系，避免误删共享资源
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::*;
use crate::brf::encoded;

impl Work<'_> {
    fn edit(&mut self, id: usize) -> Result<&mut Archive> {
        let a = &self.src.summary.archives[id];
        ensure!(a.editable, "不能修改本体或外部包 {}", a.file);
        if let std::collections::btree_map::Entry::Vacant(e) = self.edits.entry(id) {
            e.insert(read(self.src, id)?);
        }
        Ok(self.edits.get_mut(&id).unwrap())
    }
    fn material_data(&self, old: Option<&Record>) -> Result<Vec<u8>> {
        let req = self.req;
        let mut bytes = req.flags.unwrap_or(0).to_le_bytes().to_vec();
        let shader = req.shader.as_deref().unwrap_or("simple_shader");
        valid(shader)?;
        bytes.extend(encoded(shader));
        let maps = req
            .maps
            .clone()
            .unwrap_or_else(|| std::array::from_fn(|_| "none".into()));
        for (i, map) in maps.iter().enumerate() {
            if !none(map) {
                valid(map)?;
                let exists = self
                    .dst
                    .images
                    .iter()
                    .any(|im| crate::key(&im.name) == crate::key(map) && im.path.is_some());
                ensure!(
                    exists || old.is_some_and(|r| r.field(i + 1).ok().as_ref() == Some(map)),
                    "未找到贴图 {map}"
                );
            }
            bytes.extend(encoded(map));
        }
        let values = req.specular.unwrap_or([0.; 4]);
        ensure!(
            values.iter().all(|v| v.is_finite()),
            "材质参数必须是有限数值"
        );
        bytes.extend(values.into_iter().flat_map(f32::to_le_bytes));
        Ok(bytes)
    }
    pub fn add_material(&mut self) -> Result<()> {
        let name = self.req.name.as_deref().context("请提供材质名称")?;
        valid(name)?;
        ensure!(
            !self.dst.materials.contains_key(&name.to_ascii_lowercase()),
            "已有同名材质"
        );
        self.out
            .insert("material", Record::new(name, self.material_data(None)?));
        self.map("material", "", name, "insert");
        Ok(())
    }
    pub fn selection(&self) -> Result<Vec<(usize, &'static str, String)>> {
        let mut list = vec![];
        let p = &self.req.pick;
        for &i in &p.meshes {
            let m = self.src.meshes.get(i).context("网格编号无效")?;
            list.push((m.source, "mesh", m.record.name.clone()));
        }
        let materials = self.src.materials().collect::<Vec<_>>();
        for &i in &p.materials {
            let m = materials.get(i).context("材质编号无效")?;
            list.push((m.source, "material", m.record.name.clone()));
        }
        for &i in &p.textures {
            let t = self.src.images.get(i).context("贴图编号无效")?;
            list.push((
                t.source.context("独立 DDS 不能当作 BRF 记录修改")?,
                "texture",
                t.name.clone(),
            ));
        }
        ensure!(!list.is_empty(), "请选择资源");
        Ok(list)
    }
    fn protect(&self, kind: &str, name: &str) -> Result<()> {
        let c = self.src;
        let used = match kind {
            "material" => c
                .meshes
                .iter()
                .any(|m| m.record.material.eq_ignore_ascii_case(name)),
            "texture" => c.materials().any(|e| {
                e.record
                    .maps
                    .iter()
                    .any(|s| crate::key(s) == crate::key(name))
            }),
            _ => c.roster.items.iter().flat_map(|i| &i.models).any(|m| {
                m.name.eq_ignore_ascii_case(name)
                    || m.name.eq_ignore_ascii_case(crate::brf::family(name).0)
            }),
        };
        ensure!(!used, "{name} 仍有引用，请先处理引用或改用复制");
        Ok(())
    }
    pub fn cut(&mut self) -> Result<()> {
        for (s, kind, name) in self.selection()? {
            if self.src.root == self.dst.root {
                ensure!(
                    self.out
                        .records(kind)
                        .filter(|r| r.name.eq_ignore_ascii_case(&name))
                        .count()
                        == 1,
                    "目标包存在同名记录"
                );
                ensure!(
                    self.src.summary.archives[s].file != self.archive,
                    "剪切需要另一个目标 BRF"
                );
            } else {
                ensure!(
                    self.plan
                        .mapping
                        .iter()
                        .any(|m| m["kind"] == kind && m["from"] == name && m["action"] == "insert"),
                    "剪切未产生新记录，已保留来源"
                );
                self.protect(kind, &name)?;
            }
            self.edit(s)?.remove(kind, &name)?;
            self.map(kind, &name, "", "cut");
        }
        Ok(())
    }
    fn rename(&mut self, s: usize, kind: &str, name: &str, new: &str) -> Result<()> {
        valid(new)?;
        let c = self.src;
        let mut refs = vec![];
        match kind {
            "mesh" => {
                ensure!(
                    !c.meshes
                        .iter()
                        .any(|m| m.record.name.eq_ignore_ascii_case(new)),
                    "模型重名"
                );
                if self.protect(kind, name).is_err() {
                    self.plan
                        .warnings
                        .insert("物品定义可能需要同步修改，OpenBRF Studio 不写物品表".into());
                }
            }
            "material" => {
                ensure!(
                    !c.materials.contains_key(&new.to_ascii_lowercase()),
                    "材质重名"
                );
                ensure!(
                    c.materials[&name.to_ascii_lowercase()].len() == 1,
                    "同名材质不唯一，不能自动改引用"
                );
                for m in &c.meshes {
                    if m.record.material.eq_ignore_ascii_case(name) {
                        refs.push((m.source, "mesh", m.record.name.clone(), 0));
                    }
                }
            }
            _ => {
                let from = crate::key(name);
                ensure!(
                    c.images
                        .iter()
                        .filter(|i| crate::key(&i.name) == from && i.source.is_some())
                        .count()
                        == 1,
                    "贴图定义不唯一"
                );
                ensure!(
                    !c.images
                        .iter()
                        .any(|i| crate::key(&i.name) == crate::key(new)),
                    "贴图重名"
                );
                let t = c
                    .images
                    .iter()
                    .find(|i| i.source == Some(s) && i.name == name)
                    .context("找不到贴图")?;
                ensure!(
                    t.frames.is_empty() && new.to_ascii_lowercase().ends_with(".dds"),
                    "只能改名单帧 .dds 贴图"
                );
                let bytes = fs::read(t.path.as_ref().context("找不到 DDS")?)?;
                self.job
                    .add(false, format!("Textures/{new}"), None, Some(bytes))?;
                self.plan
                    .warnings
                    .insert("原始 DDS 保留在磁盘，仅改名定义并复制图像".into());
                for m in c.materials() {
                    for (i, map) in m.record.maps.iter().enumerate() {
                        if crate::key(map) == from {
                            refs.push((m.source, "material", m.record.name.clone(), i + 1));
                        }
                    }
                }
            }
        }
        for (id, k, label, slot) in refs {
            let r = self.edit(id)?;
            r.one(k, &label)?;
            let v = if kind == "texture" {
                &new[..new.len() - 4]
            } else {
                new
            };
            r.records_mut(k)
                .find(|r| r.name == label)
                .unwrap()
                .set(slot, v)?;
            self.map(k, &label, v, "reference");
        }
        let a = self.edit(s)?;
        a.one(kind, name)?;
        a.records_mut(kind)
            .find(|r| r.name == name)
            .unwrap()
            .rename(new);
        self.map(kind, name, new, "rename");
        Ok(())
    }
    pub fn local(&mut self) -> Result<()> {
        let list = self.selection()?;
        ensure!(
            list.len() == 1 || self.req.op == Op::Delete,
            "请单选一个资源"
        );
        for (s, kind, name) in list {
            match self.req.op {
                Op::Delete => {
                    self.protect(kind, &name)?;
                    self.edit(s)?.remove(kind, &name)?;
                    self.map(kind, &name, "", "delete");
                }
                Op::Rename => self.rename(
                    s,
                    kind,
                    &name,
                    self.req.name.as_deref().context("需要新名称")?,
                )?,
                _ => {
                    ensure!(kind == "material", "请选中一个材质");
                    ensure!(
                        self.req.shader.is_some()
                            && self.req.maps.is_some()
                            && self.req.flags.is_some()
                            && self.req.specular.is_some(),
                        "更新材质须提供所有参数"
                    );
                    let old = self.edit(s)?.one(kind, &name)?.clone();
                    let data = self.material_data(Some(&old))?;
                    self.edit(s)?
                        .records_mut(kind)
                        .find(|r| r.name == name)
                        .unwrap()
                        .data = data;
                    let users = self
                        .src
                        .meshes
                        .iter()
                        .filter(|m| m.record.material.eq_ignore_ascii_case(&name))
                        .count();
                    self.plan
                        .warnings
                        .insert(format!("{users} 个网格引用此材质名"));
                    self.map(kind, &name, &name, "update");
                }
            }
        }
        Ok(())
    }
}
