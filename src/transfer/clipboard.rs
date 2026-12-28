/*
 * [INPUT]: 来源 MOD 的选集，或另一个窗口留下的选集
 * [OUTPUT]: 带来源摘要的复制、剪切请求
 * [POS]: 多个窗口之间交接资源的专用剪贴板
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Op, Pick, Request, stamp};
use crate::{Catalog, index::user_cache};
use anyhow::{Context, Result, ensure};
use std::{fs, io::Write, path::PathBuf};

const LIMIT: u64 = 8 * 1024 * 1024;

/// 剪贴板文件只记录来源目录、编号和来源摘要，不含资源内容。
#[derive(Clone, Debug)]
pub struct Clipboard(PathBuf);

impl Clipboard {
    /// 本机用户所有窗口共用的剪贴板。
    pub fn shared() -> Result<Self> {
        Ok(Self::at(
            user_cache()
                .context("找不到本机缓存目录")?
                .join("clipboard.json"),
        ))
    }

    pub fn at(path: PathBuf) -> Self {
        Self(path)
    }

    pub fn copy(&self, from: &Catalog, op: Op, pick: Pick) -> Result<()> {
        let (module, game) = from.directories();
        let request = Request {
            op,
            pick,
            source: Some(module.into()),
            source_game: game.map(Into::into),
            stamp: Some(stamp(from)?),
            ..Request::new(op)
        };
        let folder = self.0.parent().context("剪贴板缺少所在目录")?;
        fs::create_dir_all(folder)?;
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        file.write_all(&serde_json::to_vec(&request)?)?;
        file.persist(&self.0)?;
        Ok(())
    }

    pub fn paste(&self) -> Result<Request> {
        ensure!(
            self.0.is_file() && self.0.metadata()?.len() < LIMIT,
            "请先在 OpenBRF Studio 窗口复制资源"
        );
        let request: Request = serde_json::from_slice(&fs::read(&self.0)?)?;
        ensure!(
            matches!(request.op, Op::Copy | Op::Full | Op::Cut | Op::Action)
                && request.stamp.is_some()
                && request.source.is_some(),
            "剪贴板无效"
        );
        Ok(Request {
            archive: String::new(),
            ..request
        })
    }
}
