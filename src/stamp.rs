/*
 * [INPUT]: 文件路径
 * [OUTPUT]: Stamp，用于判断文件在两次读取之间是否变化
 * [POS]: 索引、深度检查和写回共用的文件时间戳
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use std::{path::Path, time::SystemTime};

#[derive(PartialEq, Clone, Debug)]
pub(crate) struct Stamp {
    size: u64,
    modified: SystemTime,
    #[cfg(windows)]
    created: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
}

impl Stamp {
    pub fn of(path: &Path) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let m = path.metadata().ok()?;
        Some(Self {
            size: m.len(),
            modified: m.modified().ok()?,
            #[cfg(windows)]
            created: m.created().ok()?,
            #[cfg(unix)]
            identity: (m.dev(), m.ino(), m.ctime(), m.ctime_nsec()),
        })
    }
}
