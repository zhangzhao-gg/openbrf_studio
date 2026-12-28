/*
 * [INPUT]: 目标 MOD、显式来源和文件快照
 * [OUTPUT]: 计划摘要、批量写入及撤销重做
 * [POS]: 资源迁移唯一落盘入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use crate::edit::{
    digest,
    store::{exclusive_lock, prepare, real_folder, regular},
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    pub source: bool,
    pub source_id: Option<String>,
    pub before: Option<String>,
    pub after: Option<String>,
}
type Snapshot = Option<Vec<u8>>;
type Step = Vec<Change>;
#[derive(Default, Serialize, Deserialize)]
struct History {
    undo: Vec<Step>,
    redo: Vec<Step>,
}

pub(super) struct Job<'a> {
    pub root: &'a Path,
    pub source: Option<&'a Path>,
    pub changes: Step,
    data: Vec<(Snapshot, Snapshot)>,
    history: History,
    dir: PathBuf,
    pub revision: String,
}

fn folder(p: &Path, create: bool) -> Result<()> {
    if create && !p.try_exists()? {
        fs::create_dir(p)?;
    }
    match p.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound && !create => Ok(()),
        _ => real_folder(p),
    }
}
fn read(p: &Path) -> Result<Option<Vec<u8>>> {
    match p.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        _ => {
            regular(p)?;
            Ok(Some(fs::read(p)?))
        }
    }
}
fn hash(v: &Option<Vec<u8>>) -> Option<String> {
    v.as_deref().map(digest)
}

/// 语言文件夹的名称，例如 cn、pt-PT。
pub(super) fn is_language(name: &str) -> bool {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b == b'_' || b == b'-';
    !name.is_empty() && name.bytes().all(plain)
}
fn relative(name: &str) -> Result<()> {
    if matches!(
        name,
        "module.ini"
            | "actions.txt"
            | "skins.txt"
            | "item_kinds1.txt"
            | "scene_props.txt"
            | "troops.txt"
            | "ids.json"
            | "Resource/merges.json"
            | "Data/skeleton_bodies.xml"
    ) {
        return Ok(());
    }
    let script = name.strip_prefix("lua/creatures/");
    if let Some(file) = script.or_else(|| name.strip_prefix("lua/machines/")) {
        ensure!(
            file.strip_suffix(".lua")
                .or_else(|| file.strip_suffix(".json"))
                .is_some_and(
                    |s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                ),
            "无效资源路径"
        );
        return Ok(());
    }
    if let Some((language, table)) = name
        .strip_prefix("languages/")
        .and_then(|rest| rest.split_once('/'))
    {
        ensure!(
            matches!(table, "item_kinds.csv" | "troops.csv") && is_language(language),
            "无效资源路径"
        );
        return Ok(());
    }
    let (dir, file) = name.split_once('/').context("无效路径")?;
    ensure!(
        !file.contains(['/', '\\', ':', '\0']) && !file.starts_with('.') && file.len() <= 255,
        "非法文件名"
    );
    let ext = file.to_ascii_lowercase();
    ensure!(
        (dir == "Resource" && ext.ends_with(".brf"))
            || (dir == "Textures" && ext.ends_with(".dds")),
        "无效资源路径"
    );
    super::safe_file(file)
}
fn dirs(root: &Path, create: bool) -> Result<PathBuf> {
    real_folder(root)?;
    let mut p = root.to_owned();
    for name in ["Resource", ".openbrf-studio", "transfers"] {
        p.push(name);
        folder(&p, create)?;
    }
    Ok(p)
}
impl<'a> Job<'a> {
    pub fn new(root: &'a Path, source: Option<&'a Path>) -> Result<Self> {
        let dir = dirs(root, false)?;
        let existing = read(&dir.join("history.json"))?;
        let history = match &existing {
            Some(b) => serde_json::from_slice(b)?,
            None => History::default(),
        };
        Ok(Self {
            root,
            source,
            changes: vec![],
            data: vec![],
            history,
            dir,
            revision: hash(&existing).unwrap_or_default(),
        })
    }
    /// 文件的完整路径。逐级确认所在目录不是链接，`create` 时补上缺少的目录。
    fn path(&self, source: bool, name: &str, create: bool) -> Result<PathBuf> {
        relative(name)?;
        let root = if source {
            self.source
                .context("跨 MOD 剪切历史需要显式提供原来源目录")?
        } else {
            self.root
        };
        let path = root.join(name);
        let mut dir = root.to_owned();
        for part in Path::new(name).parent().into_iter().flatten() {
            dir.push(part);
            folder(&dir, create)?;
        }
        Ok(path)
    }
    pub fn add(
        &mut self,
        source: bool,
        name: String,
        expected: Option<&str>,
        after: Option<Vec<u8>>,
    ) -> Result<()> {
        let path = self.path(source, &name, false)?;
        let before = read(&path)?;
        ensure!(
            hash(&before).as_deref() == expected,
            "文件已变化或目标已存在 {name}"
        );
        if before == after {
            return Ok(());
        }
        ensure!(
            !self
                .changes
                .iter()
                .any(|c| c.source == source && c.path.eq_ignore_ascii_case(&name)),
            "重复写入 {name}"
        );
        self.changes.push(Change {
            path: name,
            source,
            source_id: if source {
                self.source
                    .map(|p| digest(p.as_os_str().as_encoded_bytes()))
            } else {
                None
            },
            before: hash(&before),
            after: hash(&after),
        });
        self.data.push((before, after));
        Ok(())
    }
    fn blob(&self, id: &str) -> Result<PathBuf> {
        ensure!(
            id.len() == 64 && id.bytes().all(|b| b.is_ascii_hexdigit()),
            "无效快照编号"
        );
        Ok(self.dir.join(format!("{id}.bin")))
    }
    fn load(&self, id: &str) -> Result<Vec<u8>> {
        let bytes = read(&self.blob(id)?)?.context("没有可用快照")?;
        ensure!(digest(&bytes) == id, "快照已损坏");
        Ok(bytes)
    }
    pub fn restore(&mut self, redo: bool) -> Result<()> {
        let h = &mut self.history;
        let mut step =
            if redo { h.redo.pop() } else { h.undo.pop() }.context("没有可用的资源操作历史")?;
        if redo {
            h.undo.push(step.clone())
        } else {
            h.redo.push(step.clone());
            step.reverse()
        }
        for change in step {
            if change.source {
                let p = self
                    .source
                    .context("跨 MOD 剪切历史需要显式提供原来源目录")?;
                ensure!(
                    Some(digest(p.as_os_str().as_encoded_bytes())) == change.source_id,
                    "来源目录与剪切记录不符，请显式提供原来源目录"
                );
            }
            let (from, to) = if redo {
                (change.before, change.after)
            } else {
                (change.after, change.before)
            };
            let bytes = to.as_deref().map(|id| self.load(id)).transpose()?;
            self.add(change.source, change.path, from.as_deref(), bytes)?;
        }
        Ok(())
    }
    fn snapshots(&self) -> Result<()> {
        for bytes in self.data.iter().flat_map(|(a, b)| [a, b]).flatten() {
            let id = digest(bytes);
            let path = self.blob(&id)?;
            if !path.try_exists()? {
                prepare(&self.dir, bytes)?.persist_noclobber(&path)?;
            }
            self.load(&id)?;
        }
        Ok(())
    }
    fn write(&self, i: usize, rollback: bool) -> Result<()> {
        let c = &self.changes[i];
        let path = self.path(c.source, &c.path, true)?;
        let (a, b) = &self.data[i];
        let (old, new) = if rollback { (b, a) } else { (a, b) };
        ensure!(&read(&path)? == old, "写入前文件发生变化 {}", c.path);
        if let Some(bytes) = new {
            let dir = path.parent().context("无效路径")?;
            let f = prepare(dir, bytes)?;
            if old.is_some() {
                let mode = path.metadata()?.permissions();
                ensure!(!mode.readonly(), "文件只读 {}", c.path);
                f.as_file().set_permissions(mode)?;
                f.persist(path)?;
            } else {
                f.persist_noclobber(path)?;
            }
        } else {
            fs::remove_file(path)?;
        }
        Ok(())
    }
    pub fn commit(&mut self, history: bool, verify: impl FnOnce() -> Result<()>) -> Result<()> {
        if self.changes.is_empty() {
            return Ok(());
        }
        let mut roots = vec![self.root];
        if self.changes.iter().any(|c| c.source) {
            roots.push(self.source.context("需要来源")?);
        }
        roots.sort();
        roots.dedup();
        let mut locks = vec![];
        for root in roots {
            let dir = dirs(root, true)?;
            let base = dir.parent().unwrap();
            if !base.join(".gitignore").try_exists()? {
                prepare(base, b"*\n")?.persist_noclobber(base.join(".gitignore"))?;
            }
            locks.push(exclusive_lock(&base.join("transfer.lock"))?);
        }
        let journal = self.dir.join("history.json");
        ensure!(
            hash(&read(&journal)?).unwrap_or_default() == self.revision,
            "历史已改变，请重新预览"
        );
        if !history {
            self.history.undo.push(self.changes.clone());
            self.history.redo.clear();
        }
        self.snapshots()?;
        let next = prepare(&self.dir, &serde_json::to_vec(&self.history)?)?;
        let mut done = 0;
        let apply = || -> Result<()> {
            for i in 0..self.changes.len() {
                self.write(i, false)?;
                done += 1;
            }
            verify()?;
            next.persist(journal)?;
            Ok(())
        };
        if let Err(error) = apply() {
            let failures = (0..done)
                .rev()
                .filter_map(|i| self.write(i, true).err())
                .collect::<Vec<_>>();
            if !failures.is_empty() {
                bail!(
                    "{error:#}，恢复失败 {failures:?}，快照位于 {}",
                    self.dir.display()
                )
            }
            return Err(error.context("资源操作失败，已回滚"));
        }
        Ok(())
    }
}
