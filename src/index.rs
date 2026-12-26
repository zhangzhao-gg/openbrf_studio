/*
 * [INPUT]: 资源包路径、时间戳与解析结果
 * [OUTPUT]: 可复用的上次解析结果，按 MOD 存放在系统缓存目录
 * [POS]: 打开 MOD 时跳过未变化的资源包
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 索引只是加速。文件缺失、版本不符或内容损坏时照常解析 BRF。
use crate::{
    brf::{Bank, Bone, Bounds, Material, Shader, Skeleton},
    edit::digest,
    stamp::Stamp,
};
use std::{
    collections::HashMap,
    env, fs,
    io::Write,
    ops::Range,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

// 任何字段或解析规则变化都要更换，旧文件随之失效。
const MAGIC: &[u8] = concat!("openbrf-studio ", env!("CARGO_PKG_VERSION"), " index 1\n").as_bytes();
// 刚写完的文件可能在同一时间刻度内再次变化，不收录。
const SETTLED: Duration = Duration::from_secs(2);
const UNUSED: Duration = Duration::from_secs(60 * 24 * 3600);

pub(crate) trait Pack: Sized {
    fn pack(&self, out: &mut Vec<u8>);
    fn unpack(input: &mut &[u8]) -> Option<Self>;
}

macro_rules! number {
    ($($t:ty),*) => {$(
        impl Pack for $t {
            fn pack(&self, out: &mut Vec<u8>) {
                out.extend(self.to_le_bytes());
            }
            fn unpack(input: &mut &[u8]) -> Option<Self> {
                let (head, tail) = input.split_first_chunk()?;
                *input = tail;
                Some(Self::from_le_bytes(*head))
            }
        }
    )*};
}
number!(u32, i32, u64, i64, f32);

impl Pack for usize {
    fn pack(&self, out: &mut Vec<u8>) {
        (*self as u64).pack(out);
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        u64::unpack(input)?.try_into().ok()
    }
}
impl Pack for String {
    fn pack(&self, out: &mut Vec<u8>) {
        self.len().pack(out);
        out.extend(self.as_bytes());
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        let length = usize::unpack(input)?;
        let (head, tail) = input.split_at_checked(length)?;
        *input = tail;
        Some(std::str::from_utf8(head).ok()?.to_owned())
    }
}
impl<T: Pack> Pack for Vec<T> {
    fn pack(&self, out: &mut Vec<u8>) {
        self.len().pack(out);
        self.iter().for_each(|v| v.pack(out));
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        let count = usize::unpack(input)?;
        // 每项至少一个字节，拒绝损坏文件中的超大数量
        if count > input.len() {
            return None;
        }
        (0..count).map(|_| T::unpack(input)).collect()
    }
}
impl<T: Pack> Pack for Option<T> {
    fn pack(&self, out: &mut Vec<u8>) {
        u32::from(self.is_some()).pack(out);
        if let Some(v) = self {
            v.pack(out);
        }
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        match u32::unpack(input)? {
            0 => Some(None),
            1 => T::unpack(input).map(Some),
            _ => None,
        }
    }
}
impl<T: Pack> Pack for Range<T> {
    fn pack(&self, out: &mut Vec<u8>) {
        self.start.pack(out);
        self.end.pack(out);
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        Some(T::unpack(input)?..T::unpack(input)?)
    }
}
impl<T: Pack, const N: usize> Pack for [T; N] {
    fn pack(&self, out: &mut Vec<u8>) {
        self.iter().for_each(|v| v.pack(out));
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        let values: Vec<T> = (0..N).map(|_| T::unpack(input)).collect::<Option<_>>()?;
        values.try_into().ok()
    }
}
impl<A: Pack, B: Pack> Pack for (A, B) {
    fn pack(&self, out: &mut Vec<u8>) {
        self.0.pack(out);
        self.1.pack(out);
    }
    fn unpack(input: &mut &[u8]) -> Option<Self> {
        Some((A::unpack(input)?, B::unpack(input)?))
    }
}

/// 列全字段，新增字段而没有收录时编译失败。
macro_rules! record {
    ($t:ident { $($field:ident),* $(,)? }) => {
        impl $crate::index::Pack for $t {
            fn pack(&self, out: &mut Vec<u8>) {
                let Self { $($field),* } = self;
                $($crate::index::Pack::pack($field, out);)*
            }
            fn unpack(input: &mut &[u8]) -> Option<Self> {
                Some(Self { $($field: $crate::index::Pack::unpack(input)?),* })
            }
        }
    };
}
pub(crate) use record;
record!(Bank {
    shaders,
    meshes,
    materials,
    textures,
    skeletons,
    animations
});
record!(Material {
    name,
    shader,
    maps,
    map_bytes,
    flags,
    specular
});
record!(Bounds {
    min,
    max,
    size,
    center
});
record!(Shader {
    name,
    fallbacks,
    hash
});
record!(Bone {
    name,
    parent,
    axes,
    position
});
record!(Skeleton { name, bones });

fn directory() -> Option<PathBuf> {
    if let Some(dir) = env::var_os("OPENBRF_STUDIO_CACHE") {
        // 设为空值时停用
        return (!dir.is_empty()).then(|| dir.into());
    }
    user_cache()
}

/// 本机用户的缓存目录。
pub(crate) fn user_cache() -> Option<PathBuf> {
    let base = if cfg!(windows) {
        env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else if cfg!(target_os = "macos") {
        env::home_dir().map(|h| h.join("Library/Caches"))
    } else {
        env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| env::home_dir().map(|h| h.join(".cache")))
    };
    Some(base?.join("openbrf-studio"))
}

/// 一个 MOD 上次的解析结果。
pub(crate) struct Index {
    file: Option<PathBuf>,
    data: Vec<u8>,
    entries: HashMap<String, (Stamp, Range<usize>)>,
}

impl Index {
    pub fn open(root: &Path) -> Self {
        let name = &digest(root.as_os_str().as_encoded_bytes())[..32];
        let file = directory().map(|d| d.join(format!("{name}.index")));
        let data = file
            .as_ref()
            .and_then(|f| fs::read(f).ok())
            .unwrap_or_default();
        let entries = Self::entries(&data).unwrap_or_default();
        Self {
            file,
            data,
            entries,
        }
    }

    fn entries(data: &[u8]) -> Option<HashMap<String, (Stamp, Range<usize>)>> {
        let mut input = data.strip_prefix(MAGIC)?;
        let count = u32::unpack(&mut input)?;
        let mut entries = HashMap::new();
        for _ in 0..count {
            let path = String::unpack(&mut input)?;
            let stamp = Stamp::unpack(&mut input)?;
            let length = usize::unpack(&mut input)?;
            let start = data.len() - input.len();
            input = input.split_at_checked(length)?.1;
            entries.insert(path, (stamp, start..start + length));
        }
        input.is_empty().then_some(entries)
    }

    pub fn get(&self, path: &Path, stamp: &Stamp) -> Option<Bank> {
        let (known, range) = self.entries.get(path.to_str()?)?;
        if known != stamp {
            return None;
        }
        let mut input = &self.data[range.clone()];
        let bank = Bank::unpack(&mut input)?;
        input.is_empty().then_some(bank)
    }

    /// 有资源包变化时重写。写入失败只影响下次打开的速度。
    pub fn save<'a>(&self, banks: impl Iterator<Item = (&'a Path, &'a Stamp, &'a Bank)>) {
        let Some(file) = &self.file else { return };
        let before = SystemTime::now() - SETTLED;
        let mut count = 0u32;
        let mut body = vec![];
        for (path, stamp, bank) in banks {
            let (Some(path), true) = (path.to_str(), stamp.before(before)) else {
                continue;
            };
            path.to_owned().pack(&mut body);
            stamp.pack(&mut body);
            let mut packed = vec![];
            bank.pack(&mut packed);
            packed.len().pack(&mut body);
            body.extend(packed);
            count += 1;
        }
        let write = || -> std::io::Result<()> {
            let dir = file.parent().unwrap_or(Path::new("."));
            fs::create_dir_all(dir)?;
            let mut temporary = tempfile::NamedTempFile::new_in(dir)?;
            temporary.write_all(MAGIC)?;
            temporary.write_all(&count.to_le_bytes())?;
            temporary.write_all(&body)?;
            temporary.persist(file)?;
            for old in fs::read_dir(dir)?.flatten() {
                let stale = old
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > UNUSED));
                if stale && old.path().extension().is_some_and(|e| e == "index") {
                    let _ = fs::remove_file(old.path());
                }
            }
            Ok(())
        };
        let _ = write();
    }
}
