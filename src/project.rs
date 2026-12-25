/*
 * [INPUT]: 目录、是否自动寻找本体、环境变量与 module.ini
 * [OUTPUT]: 资源包顺序及贴图索引
 * [POS]: 解析库的文件定位层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 解析外部目录。资源引用只在已枚举的文件名中匹配。
use crate::{parallel, stamp::Stamp};
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    env, fs,
    path::{Path, PathBuf},
};

pub(crate) type Files = BTreeMap<String, PathBuf>;
pub(crate) fn files(dir: &Path, ext: &str) -> Result<Files> {
    let mut result = Files::new();
    if !dir.is_dir() {
        return Ok(result);
    }
    for item in fs::read_dir(dir)? {
        let item = item?;
        let path = item.path();
        if !item.file_type()?.is_file()
            || !path
                .extension()
                .is_some_and(|x| x.eq_ignore_ascii_case(ext))
        {
            continue;
        }
        let key = path
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_ascii_lowercase();
        ensure!(
            result.insert(key, path).is_none(),
            "目录内存在仅大小写不同的同名资源 {}",
            dir.display()
        );
    }
    Ok(result)
}

fn find_game(module: &Path) -> Option<PathBuf> {
    let mut dirs = vec![
        env::var_os("WARBAND_DIR").map(PathBuf::from),
        module.parent()?.parent().map(Path::to_owned),
    ];
    if let Some(home) = env::home_dir() {
        for path in [
            "Library/Application Support/Steam",
            ".local/share/Steam",
            ".steam/steam",
        ] {
            dirs.push(Some(
                home.join(path).join("steamapps/common/MountBlade Warband"),
            ));
        }
    }
    if let Some(p) = env::var_os("ProgramFiles(x86)") {
        dirs.push(Some(
            PathBuf::from(p).join("Steam/steamapps/common/MountBlade Warband"),
        ));
    }
    dirs.into_iter()
        .flatten()
        .find(|p| p.join("CommonRes").is_dir())
}

#[derive(Default)]
pub(crate) struct Textures {
    local: Files,
    base: Files,
    adjacent: BTreeMap<PathBuf, Files>,
    hd: Files,
}
impl Textures {
    pub fn names(&self, dir: &Path) -> Vec<&str> {
        let adjacent = self.adjacent.get(dir).into_iter().flat_map(|f| f.values());
        let names = self
            .local
            .values()
            .chain(self.base.values())
            .chain(adjacent)
            .chain(self.hd.values())
            .filter_map(|p| p.file_stem()?.to_str())
            .collect::<std::collections::BTreeSet<_>>();
        names.into_iter().collect()
    }

    pub fn all(&self) -> impl Iterator<Item = &PathBuf> {
        self.local
            .values()
            .chain(self.base.values())
            .chain(self.adjacent.values().flat_map(|f| f.values()))
            .chain(self.hd.values())
    }
    pub fn resolve(&self, dir: &Path, name: &str) -> Option<&PathBuf> {
        self.local
            .get(name)
            .or_else(|| self.base.get(name))
            .or_else(|| self.adjacent.get(dir)?.get(name))
            .or_else(|| self.hd.get(name))
    }
}

pub(crate) struct Project {
    pub root: PathBuf,
    pub game: Option<PathBuf>,
    pub archives: Vec<(PathBuf, Option<usize>)>,
    pub missing: Vec<String>,
    pub textures: Textures,
    /// 决定索引内容的目录与文本表，任何一项变化都需要重新扫描。
    pub inputs: Vec<(PathBuf, Option<Stamp>)>,
}

pub(crate) fn directives(ini: &str) -> impl Iterator<Item = (usize, bool, &str)> {
    ini.trim_start_matches('\u{feff}')
        .lines()
        .enumerate()
        .filter_map(|(i, s)| {
            let (kind, value) = s.split('#').next()?.split_once('=')?;
            let is_mod = match kind.trim() {
                "load_resource" => false,
                "load_mod_resource" | "load_module_resource" => true,
                _ => return None,
            };
            Some((i + 1, is_mod, value.split_whitespace().next()?))
        })
}

impl Project {
    pub fn open(dir: &Path, game: Option<&Path>, discover: bool) -> Result<Self> {
        let root = dir.canonicalize().context("找不到 MOD 目录")?;
        let mut inputs: Vec<PathBuf> = [
            "module.ini",
            "Resource",
            "Textures",
            "Data",
            "languages/cns",
            "item_kinds1.txt",
            "troops.txt",
            "factions.txt",
            "skins.txt",
            "actions.txt",
            "languages/cns/item_kinds.csv",
            "languages/cns/troops.csv",
            "languages/cns/factions.csv",
        ]
        .map(|name| root.join(name))
        .into();
        let game = match game {
            Some(p) => {
                ensure!(p.join("CommonRes").is_dir(), "本体目录中未找到 CommonRes");
                Some(p.canonicalize()?)
            }
            None if discover => find_game(&root),
            None => None,
        };
        if let Some(game) = &game {
            inputs.extend(["CommonRes", "Textures", "TexturesHD"].map(|name| game.join(name)));
        }
        // 先取时间戳再读目录，读取期间的改动会触发下一次扫描。
        let inputs = inputs
            .into_iter()
            .map(|path| {
                let stamp = Stamp::of(&path);
                (path, stamp)
            })
            .collect();
        let data =
            fs::read(root.join("module.ini")).context("请选择含 module.ini 的 MOD 根目录")?;
        let ini = String::from_utf8_lossy(&data);
        // OpenBRF 预览始终检查 MOD 的 Textures，不依赖游戏的扫描开关。
        let base = game.as_ref().filter(|g| **g != root);
        let folders = [
            (Some(root.join("Textures")), "dds"),
            (Some(root.join("Resource")), "brf"),
            (Some(root.join("Data")), "brf"),
            (game.as_ref().map(|g| g.join("CommonRes")), "brf"),
            (game.as_ref().map(|g| g.join("TexturesHD")), "dds"),
            (base.map(|g| g.join("Textures")), "dds"),
        ];
        let mut listed = parallel::map(&folders, |(dir, ext)| {
            dir.as_ref().map_or(Ok(Files::new()), |dir| files(dir, ext))
        })
        .into_iter();
        let mut next = || listed.next().expect("与目录数量一致");
        let (textures, local, special, common) = (next()?, next()?, next()?, next()?);
        let textures = Textures {
            local: textures,
            hd: next()?,
            base: next()?,
            adjacent: BTreeMap::new(),
        };
        let mut project = Self {
            root,
            game,
            archives: vec![],
            missing: vec![],
            textures,
            inputs,
        };
        for key in [
            "core_shaders",
            "core_textures",
            "core_materials",
            "core_pictures",
            "core_ui_meshes",
        ] {
            let path = special
                .get(key)
                .or_else(|| local.get(key))
                .or_else(|| common.get(key));
            project.add(path, key, None);
        }
        for (line, is_mod, name) in directives(&ini) {
            let bank = if is_mod { &local } else { &common };
            project.add(bank.get(&name.to_ascii_lowercase()), name, Some(line));
        }
        for (path, _) in &project.archives {
            let dir = path.parent().context("BRF 缺少父目录")?;
            if !project.textures.adjacent.contains_key(dir) {
                project
                    .textures
                    .adjacent
                    .insert(dir.to_owned(), files(dir, "dds")?);
            }
        }
        Ok(project)
    }
    fn add(&mut self, file: Option<&PathBuf>, name: &str, line: Option<usize>) {
        match file {
            Some(p) if !self.archives.iter().any(|(k, _)| k == p) => {
                self.archives.push((p.clone(), line))
            }
            None => self.missing.push(format!(
                "{}: {name}",
                line.map_or("core".into(), |i| i.to_string())
            )),
            _ => (),
        }
    }
}

#[test]
fn reads_ini_in_order() {
    let ini = "\u{feff}load_resource = foo\r\n#load_resource=off\nload_mod_resource=bar#test\nload_module_resource = baz";
    assert_eq!(
        directives(ini).collect::<Vec<_>>(),
        [(1, false, "foo"), (3, true, "bar"), (4, true, "baz")]
    );
}
