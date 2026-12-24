/*
 * [INPUT]: 来源贴图定义、磁盘文件与目标文件索引
 * [OUTPUT]: DDS 去重、序列文件与定义重映射
 * [POS]: 完整复制和外部贴图导入的统一入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::*;
use crate::key;

impl Work<'_> {
    pub(super) fn external_dds(&mut self) -> Result<()> {
        let path = self.req.file.as_ref().context("需要 DDS 路径")?;
        ensure!(
            path.extension()
                .is_some_and(|x| x.eq_ignore_ascii_case("dds")),
            "请选择 DDS 文件"
        );
        let name = self
            .req
            .name
            .as_deref()
            .or_else(|| path.file_stem()?.to_str())
            .context("无效文件名称")?;
        crate::dds::rgba(path, true)?;
        self.install(name, self.req.flags.unwrap_or(0), vec![path.clone()])?;
        Ok(())
    }
    pub(super) fn texture(
        &mut self,
        name: &str,
        source: Option<usize>,
        explicit: Option<usize>,
    ) -> Result<String> {
        let k = key(name);
        let images = &self.src.images;
        let def = explicit.or_else(|| self.src.sequence(name)).or_else(|| {
            images
                .iter()
                .position(|i| i.source.is_some() && key(&i.name) == k)
        });
        let t = def.map(|id| &images[id]);
        let flags = t.and_then(|i| i.flags).unwrap_or(0);
        let mut paths = vec![];
        if self.req.op == Op::Full
            || self.req.op == Op::Duplicate
            || t.is_some_and(|i| i.source.is_none())
        {
            if let Some(i) = t.filter(|i| !i.frames.is_empty()) {
                for frame in &i.frames {
                    let id = frame.with_context(|| format!("序列贴图 {name} 缺帧"))?;
                    paths.push(images[id].path.clone().context("缺少序列文件")?);
                }
            } else {
                let path = source
                    .and_then(|s| self.src.texture_path(s, name))
                    .or_else(|| t?.path.as_ref())
                    .with_context(|| format!("缺少贴图文件 {name}"))?;
                paths.push(path.clone());
            }
        }
        let id = (k, flags, paths.clone());
        if let Some(v) = self.textures.get(&id) {
            return Ok(v.clone());
        }
        let label = t.map_or(name, |t| &t.name);
        let new = self.install(label, flags, paths)?;
        self.textures.insert(id, new.clone());
        Ok(new)
    }
    fn install(&mut self, name: &str, flags: u32, paths: Vec<PathBuf>) -> Result<String> {
        let seq = ((flags >> 24) & 15) * 4;
        ensure!(
            paths.is_empty() || paths.len() == (seq as usize).max(1),
            "序列帧数量与标志位不匹配"
        );
        let base = if seq == 0 && name.to_ascii_lowercase().ends_with(".dds") {
            &name[..name.len() - 4]
        } else {
            name
        };
        valid(base)?;
        let blobs = paths
            .iter()
            .map(fs::read)
            .collect::<std::io::Result<Vec<_>>>()?;
        let files = self
            .dst
            .textures
            .all()
            .map(|p| (key(&crate::filename(p)), p))
            .collect::<Vec<_>>();
        let moving = self.req.op == Op::Cut && self.dst.root == self.src.root;
        for n in 0..10000 {
            let stem = if n == 0 {
                base.to_string()
            } else {
                format!("studio{n}_{base}")
            };
            let k = key(&stem);
            if self.occupied.contains(&k) {
                continue;
            }
            let def = self
                .dst
                .images
                .iter()
                .find(|i| i.source.is_some() && key(&i.name) == k);
            if !moving
                && def.is_some_and(|i| i.flags != Some(flags) || self.req.op == Op::Duplicate)
            {
                continue;
            }
            let mut pending = vec![];
            let mut clash = false;
            for (index, bytes) in blobs.iter().enumerate() {
                let file = if seq == 0 {
                    format!("{stem}.dds")
                } else {
                    format!("{stem}_{index}.dds")
                };
                let id = key(&file);
                if let Some((_, existing)) = files.iter().find(|(k, _)| k == &id) {
                    if fs::read(existing)? != *bytes {
                        clash = true;
                        break;
                    }
                } else if self.occupied.contains(&id) {
                    clash = true;
                    break;
                } else {
                    pending.push((file, bytes));
                }
            }
            if clash {
                continue;
            }
            for (file, bytes) in pending {
                self.occupied.insert(key(&file));
                self.job
                    .add(false, format!("Textures/{file}"), None, Some(bytes.clone()))?;
            }
            self.occupied.insert(k);
            let to = if seq == 0 {
                format!("{stem}.dds")
            } else {
                stem.clone()
            };
            let insert = def.is_none() || moving;
            if insert {
                self.out
                    .insert("texture", Record::new(&to, flags.to_le_bytes().to_vec()));
            }
            if paths.is_empty() && !files.iter().any(|(k, _)| k == &key(&stem)) {
                self.plan
                    .warnings
                    .insert(format!("{to} 仅复制定义，目标缺少 DDS"));
            }
            self.map(
                "texture",
                name,
                &to,
                if insert { "insert" } else { "reuse" },
            );
            return Ok(stem);
        }
        bail!("无法为贴图 {name} 分配名称")
    }
}
