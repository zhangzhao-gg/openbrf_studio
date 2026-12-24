/*
 * [INPUT]: 文件路径
 * [OUTPUT]: Stamp，用于判断文件在两次读取之间是否变化
 * [POS]: 索引、深度检查和写回共用的文件时间戳
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::index::Pack;
use std::{
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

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

    /// 最后一次修改早于 `time`。
    pub fn before(&self, time: SystemTime) -> bool {
        self.modified < time
    }
}

impl Pack for SystemTime {
    fn pack(&self, out: &mut Vec<u8>) {
        // 1970 年以前的时间按 0 记录，下次比较不相等，只会多解析一次
        let since = self.duration_since(UNIX_EPOCH).unwrap_or_default();
        since.as_secs().pack(out);
        since.subsec_nanos().pack(out);
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        let (seconds, nanos) = (u64::unpack(input)?, u32::unpack(input)?);
        UNIX_EPOCH.checked_add(Duration::new(seconds, nanos.min(999_999_999)))
    }
}

impl Pack for Stamp {
    fn pack(&self, out: &mut Vec<u8>) {
        self.size.pack(out);
        self.modified.pack(out);
        #[cfg(windows)]
        self.created.pack(out);
        #[cfg(unix)]
        {
            let (device, inode, seconds, nanos) = self.identity;
            ((device, inode), (seconds, nanos)).pack(out);
        }
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        Some(Self {
            size: Pack::unpack(input)?,
            modified: Pack::unpack(input)?,
            #[cfg(windows)]
            created: Pack::unpack(input)?,
            #[cfg(unix)]
            identity: {
                let ((device, inode), (seconds, nanos)) = Pack::unpack(input)?;
                (device, inode, seconds, nanos)
            },
        })
    }
}
