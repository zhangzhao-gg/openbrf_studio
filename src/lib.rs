/*
 * [INPUT]: project、brf 与 dds
 * [OUTPUT]: Catalog 与资源追踪结果
 * [POS]: 桌面与 CLI 共享的只读资源库
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! OpenBRF Studio 只读资源索引。桌面和 CLI 使用相同的查询结果。
mod brf;
mod dds;
mod project;
use anyhow::{Context, Result, ensure};
pub use brf::{Geometry, Material, Mesh};
use serde::Serialize;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
pub struct Source {
    pub file: String,
    pub origin: &'static str,
    pub line: Option<usize>,
    #[serde(skip)]
    path: PathBuf,
}

#[derive(Serialize)]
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
}

pub struct Catalog {
    pub summary: Summary,
    pub meshes: Vec<Entry<Mesh>>,
    materials: HashMap<String, Vec<Entry<Material>>>,
    textures: project::Files,
    root: PathBuf,
}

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
    pub maps: Vec<Map<'a>>,
}

#[derive(Serialize)]
pub struct Trace<'a> {
    pub source: &'a Source,
    pub mesh: &'a Mesh,
    pub materials: Vec<Candidate<'a>>,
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
        let p = project::Project::open(dir, game)?;
        let mut meshes = vec![];
        let mut materials: HashMap<String, Vec<Entry<Material>>> = HashMap::new();
        let mut archives = vec![];
        let (mut material_count, mut texture_count) = (0, 0);
        for (path, line) in p.archives {
            let source = archives.len();
            let bank = brf::parse(&fs::read(&path).with_context(|| path.display().to_string())?)
                .with_context(|| format!("BRF 解析失败 {}", path.display()))?;
            archives.push(Source {
                file: filename(&path),
                origin: origin(&p.root, &path),
                line,
                path,
            });
            meshes.extend(
                bank.meshes
                    .into_iter()
                    .map(|record| Entry { source, record }),
            );
            texture_count += bank.textures.len();
            material_count += bank.materials.len();
            for record in bank.materials {
                materials
                    .entry(record.name.to_ascii_lowercase())
                    .or_default()
                    .push(Entry { source, record });
            }
        }
        let summary = Summary {
            module: filename(&p.root),
            game_found: p.game.is_some(),
            archives,
            missing: p.missing,
            mesh_count: meshes.len(),
            material_count,
            texture_count,
        };
        Ok(Self {
            summary,
            meshes,
            materials,
            textures: p.textures,
            root: p.root,
        })
    }

    pub fn trace(&self, id: usize) -> Result<Trace<'_>> {
        let entry = self.meshes.get(id).context("无此网格")?;
        let mesh = &entry.record;
        let materials = self
            .materials
            .get(&mesh.material.to_ascii_lowercase())
            .into_iter()
            .flatten()
            .map(|e| self.candidate(e))
            .collect();
        Ok(Trace {
            source: &self.summary.archives[entry.source],
            mesh,
            materials,
        })
    }

    fn candidate<'a>(&'a self, e: &'a Entry<Material>) -> Candidate<'a> {
        let names = ["diffuse", "diffuse2", "normal", "environment", "specular"];
        let maps = names
            .into_iter()
            .zip(&e.record.maps)
            .filter(|(_, s)| !s.is_empty() && !s.eq_ignore_ascii_case("none"))
            .map(|(slot, name)| {
                let file = self.textures.get(&key(name));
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
            maps,
        }
    }

    pub fn geometry(&self, id: usize) -> Result<Geometry> {
        let e = self.meshes.get(id).context("无此网格")?;
        let p = &self.summary.archives[e.source].path;
        e.record.geometry(p)
    }

    pub fn texture(&self, name: &str) -> Result<Vec<u8>> {
        let path = self.textures.get(&key(name)).context("找不到贴图")?;
        dds::rgba(path)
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
