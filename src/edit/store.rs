/*
 * [INPUT]: 已索引的 MOD 资源包、修改前后摘要与新字节
 * [OUTPUT]: 同目录原子替换、原件备份、可恢复的历史
 * [POS]: 单包编辑层写入 BRF 的模块
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Difference, Plan, Source, digest};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Serialize, Deserialize, Clone)]
pub(super) struct Revision {
    before: String,
    after: String,
    difference: Difference,
}

impl From<&Plan> for Revision {
    fn from(plan: &Plan) -> Self {
        Self {
            before: plan.before_hash.clone(),
            after: plan.after_hash.clone(),
            difference: plan.difference.clone(),
        }
    }
}

// 历史先于目标文件写入。重开时按实际摘要判断最后一次替换是否完成。
#[derive(Serialize, Deserialize)]
struct Journal {
    stack: Vec<Revision>,
    pending: Revision,
    undo: bool,
}
impl Journal {
    fn resolve(mut self, current: &str) -> Vec<Revision> {
        if self.pending.after == current {
            if self.undo {
                self.stack.pop();
            } else {
                self.stack.push(self.pending);
            }
        } else if self.pending.before != current {
            return vec![];
        }
        self.stack
    }
}

pub(super) struct Store<'a> {
    source: &'a Source,
    resource: PathBuf,
    directory: PathBuf,
}

pub(crate) fn regular(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_file() && !meta.is_symlink(),
        "文件类型已变化，拒绝操作"
    );
    Ok(())
}

pub(crate) fn real_folder(path: &Path) -> Result<()> {
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() && !meta.is_symlink() && path.canonicalize()? == path,
        "不能通过链接操作目录"
    );
    Ok(())
}

pub(crate) fn prepare(folder: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    let mut staged = NamedTempFile::new_in(folder)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    Ok(staged)
}

pub(crate) fn exclusive_lock(path: &Path) -> Result<File> {
    if path.try_exists()? {
        regular(path)?;
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.try_lock().context("其他窗口正在修改此资源包")?;
    Ok(file)
}

impl<'a> Store<'a> {
    pub fn open(root: &Path, source: &'a Source) -> Result<Self> {
        let resource = root.join("Resource");
        ensure!(
            source.origin == "mod" && source.path.parent() == Some(resource.as_path()),
            "不允许修改本体或外部资源包"
        );
        real_folder(&resource)?;
        let directory = resource.join(".openbrf-studio").join(&source.file);
        Ok(Self {
            source,
            resource,
            directory,
        })
    }

    pub fn read(&self) -> Result<Vec<u8>> {
        real_folder(&self.resource)?;
        regular(&self.source.path)?;
        fs::read(&self.source.path).context("读取资源包失败")
    }

    pub fn relative_backup(&self, hash: &str) -> String {
        format!("Resource/.openbrf-studio/{}/{hash}.bak", self.source.file)
    }

    fn folders(&self, create: bool) -> Result<()> {
        let base = self.resource.join(".openbrf-studio");
        for dir in [&base, &self.directory] {
            if create && !dir.try_exists()? {
                fs::create_dir(dir)?;
                if dir == &base {
                    prepare(dir, b"*\n")?.persist_noclobber(dir.join(".gitignore"))?;
                }
            }
            real_folder(dir)?;
        }
        Ok(())
    }

    fn history(&self, current: &str) -> Result<Vec<Revision>> {
        let path = self.directory.join("history.json");
        if !path.try_exists()? {
            return Ok(vec![]);
        }
        regular(&path)?;
        ensure!(path.metadata()?.len() <= 16 * 1024 * 1024, "历史记录过大");
        let history: Journal = serde_json::from_slice(&fs::read(path)?).context("历史记录损坏")?;
        Ok(history.resolve(current))
    }

    fn load_backup(&self, hash: &str) -> Result<Vec<u8>> {
        ensure!(
            hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
            "备份摘要无效"
        );
        let file = self.directory.join(format!("{hash}.bak"));
        regular(&file)?;
        let bytes = fs::read(file)?;
        ensure!(digest(&bytes) == hash, "备份已损坏，不能继续");
        Ok(bytes)
    }

    pub fn previous(&self, current: &str) -> Result<(Vec<u8>, Difference)> {
        self.folders(false).context("该资源包还没有可用的备份")?;
        let last = self
            .history(current)?
            .pop()
            .context("没有匹配当前文件的回退记录")?;
        ensure!(last.after == current, "文件已在其他地方修改，不能回退");
        Ok((self.load_backup(&last.before)?, last.difference))
    }

    fn backup(&self, hash: &str, original: &[u8]) -> Result<()> {
        let path = self.directory.join(format!("{hash}.bak"));
        if !path.try_exists()? {
            prepare(&self.directory, original)?.persist_noclobber(path)?;
        }
        self.load_backup(hash)?;
        Ok(())
    }

    pub fn commit(&self, pending: Revision, undo: bool, bytes: &[u8]) -> Result<()> {
        self.folders(true)?;
        let _shared = exclusive_lock(&self.resource.join(".openbrf-studio/transfer.lock"))?;
        let _guard = exclusive_lock(&self.directory.join("lock"))?;
        let original = self.read()?;
        ensure!(digest(&original) == pending.before, "文件已改变，取消写入");
        let permissions = self.source.path.metadata()?.permissions();
        ensure!(!permissions.readonly(), "目标文件只读");
        let stack = self.history(&pending.before)?;
        if undo {
            ensure!(self.previous(&pending.before)?.0 == bytes, "回退历史已改变");
        } else {
            self.backup(&pending.before, &original)?;
        }
        let staged = prepare(&self.resource, bytes)?;
        staged.as_file().set_permissions(permissions)?;
        let journal = serde_json::to_vec(&Journal {
            stack,
            pending,
            undo,
        })?;
        ensure!(journal.len() <= 16 * 1024 * 1024, "历史记录过大");
        prepare(&self.directory, &journal)?.persist(self.directory.join("history.json"))?;
        ensure!(self.read()? == original, "写入前检测到文件已改变，取消写入");
        staged.persist(&self.source.path)?;
        Ok(())
    }
}
