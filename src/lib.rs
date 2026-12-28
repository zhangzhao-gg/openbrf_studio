/*
 * [INPUT]: project、brf、warband、transfer、edit、resources、smd 与 dds
 * [OUTPUT]: Catalog 的自动定位与指定目录加载、网格组、序列贴图索引和资源追踪结果
 * [POS]: 桌面与 CLI 共享的资源库
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! OpenBRF Studio 资源索引。桌面和 CLI 使用相同的查询结果。
mod brf;
mod dds;
pub mod edit;
pub mod import;
mod index;
mod parallel;
mod project;
pub mod resources;
mod smd;
mod stamp;
pub mod transfer;
#[cfg(feature = "render")]
pub mod viewport;
pub mod warband;
#[cfg(feature = "desktop")]
pub mod window;

use anyhow::{Context, Result, ensure};
pub use brf::{
    Animation, Bone, Bounds, Clip, Geometry, Material, Mesh, MeshFamily, MeshLevel, Skeleton,
};
use serde::Serialize;
use stamp::Stamp;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::OnceLock,
    time::{Duration, SystemTime},
};

#[derive(Serialize, Clone)]
pub struct Source {
    pub file: String,
    pub origin: &'static str,
    pub line: Option<usize>,
    pub editable: bool,
    /// 无法读取或解析的原因。这个包没有可用资源，其余包不受影响。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip)]
    path: PathBuf,
    #[serde(skip)]
    stamp: Option<Stamp>,
    #[serde(skip)]
    digest: OnceLock<String>,
}

impl Source {
    /// 扫描时内容的摘要，首次写回或迁移时才计算。文件在扫描后变化则报错。
    pub(crate) fn digest(&self) -> Result<&str> {
        if let Some(known) = self.digest.get() {
            return Ok(known);
        }
        let value = edit::digest(&fs::read(&self.path)?);
        ensure!(self.unchanged(), "资源已改变，请重新扫描");
        Ok(self.digest.get_or_init(|| value))
    }

    fn unchanged(&self) -> bool {
        self.stamp.is_some() && Stamp::of(&self.path) == self.stamp
    }
}

#[derive(Serialize, Clone)]
pub struct Entry<T> {
    pub source: usize,
    #[serde(flatten)]
    pub record: T,
}

#[derive(Serialize)]
pub struct Summary {
    pub module: String,
    pub game_found: bool,
    pub archives: Vec<Source>,
    pub missing: Vec<String>,
    pub mesh_count: usize,
    pub material_count: usize,
    pub texture_count: usize,
    pub dds_count: usize,
    pub item_count: usize,
    pub troop_count: usize,
    pub warnings: Vec<String>,
}

pub struct Catalog {
    pub summary: Summary,
    pub roster: warband::Roster,
    pub meshes: Vec<Entry<Mesh>>,
    pub skeletons: Vec<Entry<Skeleton>>,
    pub animations: Vec<Entry<Animation>>,
    pub images: Vec<resources::Image>,
    shaders: Vec<Entry<brf::Shader>>,
    materials: HashMap<String, Vec<Entry<Material>>>,
    textures: project::Textures,
    checks: resources::CheckCache,
    sequences: HashMap<String, usize>,
    root: PathBuf,
    game: Option<PathBuf>,
    discover_game: bool,
    inputs: Vec<(PathBuf, Option<Stamp>)>,
    opened: SystemTime,
    links: OnceLock<resources::Links>,
}

/// 供 Agent 使用的通用说明，不含本机路径。
pub const SKILL: &str = include_str!("../skills/openbrf-studio/SKILL.md");

pub const MAP_NAMES: [&str; 5] = ["diffuse", "diffuse2", "normal", "environment", "specular"];

#[derive(Serialize)]
pub struct Map<'a> {
    pub slot: &'static str,
    pub name: &'a str,
    pub file: Option<String>,
    pub origin: Option<&'static str>,
}

#[derive(Serialize)]
pub struct Candidate<'a> {
    pub source: &'a Source,
    pub name: &'a str,
    pub shader: &'a str,
    pub flags: u32,
    pub specular: [f32; 4],
    pub maps: Vec<Map<'a>>,
}

#[derive(Serialize)]
pub struct Trace<'a> {
    pub source: &'a Source,
    pub mesh: &'a Mesh,
    pub materials: Vec<Candidate<'a>>,
}

// 每个线程复用一块缓冲，避免为每个资源包重新申请和清零内存。
pub(crate) fn read<T>(path: &Path, parse: impl FnOnce(&[u8]) -> Result<T>) -> Result<T> {
    use std::{cell::RefCell, io::Read};
    thread_local!(static BUFFER: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) });
    BUFFER.with_borrow_mut(|buffer| {
        buffer.clear();
        fs::File::open(path)?.read_to_end(buffer)?;
        parse(buffer)
    })
}

fn origin(root: &Path, path: &Path) -> &'static str {
    if path.starts_with(root) {
        "mod"
    } else {
        "base"
    }
}
fn filename(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn key(name: &str) -> String {
    name.to_ascii_lowercase()
        .trim_end_matches(".dds")
        .to_owned()
}

impl Catalog {
    pub fn open(dir: &Path, game: Option<&Path>) -> Result<Self> {
        Self::open_project(dir, game, true)
    }

    /// 常驻服务只加载启动时明确传入的本体，不查找环境变量或 Steam。
    pub fn open_explicit(dir: &Path, game: Option<&Path>) -> Result<Self> {
        Self::open_project(dir, game, false)
    }

    fn open_project(dir: &Path, game: Option<&Path>, discover_game: bool) -> Result<Self> {
        let opened = SystemTime::now();
        let p = project::Project::open(dir, game, discover_game)?;
        let mut meshes = vec![];
        let mut shaders = vec![];
        let mut skeletons = vec![];
        let mut animations = vec![];
        let mut materials: HashMap<String, Vec<Entry<Material>>> = HashMap::new();
        let mut archives = vec![];
        let mut material_count = 0;
        let mut images = vec![];
        let index = index::Index::open(&p.root);
        let load = |(path, _): &(PathBuf, _)| {
            // 先取时间戳再读内容，读取期间的改动会在写回前被发现。
            let stamp = Stamp::of(path);
            if let Some(bank) = stamp.as_ref().and_then(|s| index.get(path, s)) {
                return (stamp, Ok(bank), true);
            }
            let bank = read(path, brf::parse);
            (stamp, bank, false)
        };
        let (tables, banks) = std::thread::scope(|scope| {
            let tables = scope.spawn(|| warband::Tables::read(&p.root));
            let banks = parallel::map(&p.archives, load);
            (tables.join().expect("读取兵种与物品表"), banks)
        });
        if banks.iter().any(|(_, bank, known)| !known && bank.is_ok()) {
            index.save(p.archives.iter().zip(&banks).filter_map(|((path, _), b)| {
                Some((path.as_path(), b.0.as_ref()?, b.1.as_ref().ok()?))
            }));
        }
        for ((path, line), loaded) in p.archives.into_iter().zip(banks) {
            let source = archives.len();
            let (stamp, bank, _) = loaded;
            let (bank, error) = match bank {
                Ok(bank) => (bank, None),
                Err(e) => (Default::default(), Some(format!("{e:#}"))),
            };
            archives.push(Source {
                file: filename(&path),
                stamp,
                digest: OnceLock::new(),
                origin: origin(&p.root, &path),
                line,
                editable: error.is_none()
                    && path.parent() == Some(p.root.join("Resource").as_path()),
                path,
                error,
            });
            shaders.extend(
                bank.shaders
                    .into_iter()
                    .map(|record| Entry { source, record }),
            );
            skeletons.extend(
                bank.skeletons
                    .into_iter()
                    .map(|record| Entry { source, record }),
            );
            animations.extend(
                bank.animations
                    .into_iter()
                    .map(|record| Entry { source, record }),
            );
            meshes.extend(
                bank.meshes
                    .into_iter()
                    .map(|record| Entry { source, record }),
            );
            for (name, flags) in bank.textures {
                let dir = archives[source].path.parent().context("BRF 缺少父目录")?;
                let file = p.textures.resolve(dir, &key(&name));
                images.push(resources::Image::definition(
                    &p.root,
                    &archives[source],
                    source,
                    name,
                    flags,
                    file,
                ));
            }
            material_count += bank.materials.len();
            for record in bank.materials {
                materials
                    .entry(record.name.to_ascii_lowercase())
                    .or_default()
                    .push(Entry { source, record });
            }
        }
        let roster = warband::Roster::new(&p.root, tables, &meshes, &animations);
        let texture_count = images.len();
        resources::include_extra_files(&p.root, &p.textures, &mut images);
        let sequences = resources::link_sequences(&p.textures, &archives, &mut images)?;
        let summary = Summary {
            item_count: roster.items.len(),
            troop_count: roster.troops.len(),
            warnings: archives
                .iter()
                .filter_map(|a| {
                    Some(format!(
                        "{}  无法解析，已跳过  {}",
                        a.file,
                        a.error.as_ref()?
                    ))
                })
                .chain(roster.warnings.iter().cloned())
                .collect(),
            module: filename(&p.root),
            game_found: p.game.is_some(),
            archives,
            missing: p.missing,
            mesh_count: meshes.len(),
            material_count,
            texture_count,
            dds_count: p.textures.all().count(),
        };
        Ok(Self {
            summary,
            roster,
            meshes,
            shaders,
            skeletons,
            animations,
            materials,
            images,
            sequences,
            checks: Default::default(),
            textures: p.textures,
            root: p.root,
            game: p.game,
            discover_game,
            inputs: p.inputs,
            opened,
            links: OnceLock::new(),
        })
    }

    /// 扫描后资源包、文本表或资源目录是否有变化。扫描前刚改过的文件可能在
    /// 同一时间刻度内再次变化而时间戳不变，这时也当作有变化，重新扫描一次。
    pub fn changed(&self) -> bool {
        // Windows 的系统时钟约 16 毫秒走一格
        let settled = self.opened - Duration::from_millis(50);
        let fresh = |s: &Option<Stamp>| s.as_ref().is_some_and(|s| !s.before(settled));
        let archives = &self.summary.archives;
        self.inputs
            .iter()
            .any(|(path, stamp)| fresh(stamp) || Stamp::of(path) != *stamp)
            || archives.iter().any(|a| fresh(&a.stamp) || !a.unchanged())
    }

    /// 当前索引使用的实际路径，包括自动找到的本体目录。
    pub fn directories(&self) -> (&Path, Option<&Path>) {
        (&self.root, self.game.as_deref())
    }

    pub fn materials(&self) -> impl Iterator<Item = &Entry<Material>> {
        let mut all = self.materials.values().flatten().collect::<Vec<_>>();
        all.sort_by_key(|e| (e.source, &e.record.name));
        all.into_iter()
    }

    pub fn trace(&self, id: usize) -> Result<Trace<'_>> {
        let entry = self.meshes.get(id).context("无此网格")?;
        let mesh = &entry.record;
        let materials = self.candidates(entry.source, &mesh.material);
        Ok(Trace {
            source: &self.summary.archives[entry.source],
            mesh,
            materials,
        })
    }

    pub fn candidates(&self, source: usize, name: &str) -> Vec<Candidate<'_>> {
        let definitions = self
            .materials
            .get(&name.to_ascii_lowercase())
            .map_or(&[][..], Vec::as_slice);
        let mut materials: Vec<_> = definitions
            .iter()
            .map(|e| self.candidate(e, source))
            .collect();
        if let Some(index) = preferred(definitions, source, name) {
            materials[..=index].rotate_right(1);
        }
        materials
    }
    fn candidate<'a>(&'a self, e: &'a Entry<Material>, source: usize) -> Candidate<'a> {
        let maps = MAP_NAMES
            .into_iter()
            .zip(&e.record.maps)
            .filter(|(_, s)| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
            .map(|(slot, name)| {
                let file = self.texture_path(source, name);
                Map {
                    slot,
                    name,
                    file: file.map(|p| filename(p)),
                    origin: file.map(|p| origin(&self.root, p)),
                }
            })
            .collect();
        Candidate {
            source: &self.summary.archives[e.source],
            name: &e.record.name,
            shader: &e.record.shader,
            flags: e.record.flags,
            specular: e.record.specular,
            maps,
        }
    }

    pub fn clip(&self, id: usize) -> Result<Clip> {
        let e = self.animations.get(id).context("无此动作")?;
        e.record.clip(&self.summary.archives[e.source].path)
    }
    pub fn geometry(&self, id: usize) -> Result<Geometry> {
        self.frame(id, 0)
    }
    pub fn preview_geometry(
        &self,
        id: usize,
        frame: u32,
        blend: &[(u32, f32)],
    ) -> Result<Geometry> {
        if blend.is_empty() {
            return self.frame(id, frame);
        }
        let entry = self.meshes.get(id).context("无此网格")?;
        ensure!(
            frame == 0
                && self
                    .roster
                    .skins
                    .iter()
                    .any(|s| self.roster.mesh_parts(&s.head).contains(&id)),
            "仅允许混合头部网格的基础帧"
        );
        entry
            .record
            .blend(&self.summary.archives[entry.source].path, blend)
    }

    pub fn frame(&self, id: usize, frame: u32) -> Result<Geometry> {
        let e = self.meshes.get(id).context("无此网格")?;
        let p = &self.summary.archives[e.source].path;
        e.record.geometry(p, frame)
    }

    fn texture_path(&self, source: usize, name: &str) -> Option<&PathBuf> {
        if let Some(id) = self.sequence(name) {
            return self.images[id].path.as_ref();
        }
        let dir = self.summary.archives.get(source)?.path.parent()?;
        self.textures.resolve(dir, &key(name))
    }
    pub fn texture(&self, id: usize, name: &str) -> Result<Vec<u8>> {
        self.map_pixels(id, name, false)
    }
    pub fn map_pixels(&self, id: usize, name: &str, preview: bool) -> Result<Vec<u8>> {
        let source = self.meshes.get(id).context("无此网格")?.source;
        let path = self.texture_path(source, name).context("找不到贴图")?;
        dds::rgba(path, preview)
    }

    pub fn lookup(&self, name: &str) -> Result<Vec<Trace<'_>>> {
        let hits = self
            .meshes
            .iter()
            .enumerate()
            .filter(|(_, m)| m.record.name.eq_ignore_ascii_case(name))
            .map(|(id, _)| self.trace(id))
            .collect::<Result<Vec<_>>>()?;
        ensure!(!hits.is_empty(), "找不到网格 {name}");
        Ok(hits)
    }
}

// 当前 BRF 取首个不区分大小写的匹配，跨包索引取最后一个精确匹配。
fn preferred(items: &[Entry<Material>], source: usize, name: &str) -> Option<usize> {
    items
        .iter()
        .position(|e| e.source == source)
        .or_else(|| items.iter().rposition(|e| e.record.name == name))
}

#[test]
fn same_archive_beats_last_global_definition() {
    let item = |source, name: &str| Entry {
        source,
        record: Material {
            name: name.into(),
            shader: String::new(),
            maps: Default::default(),
            map_bytes: Default::default(),
            flags: 0,
            specular: [0.; 4],
        },
    };
    let defs = [item(0, "a"), item(1, "A"), item(2, "a"), item(3, "A")];
    assert_eq!(preferred(&defs, 1, "a"), Some(1));
    assert_eq!(preferred(&defs, 4, "a"), Some(2));
}
