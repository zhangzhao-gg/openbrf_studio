/*
 * [INPUT]: scripts/corpus.sh 下载的真实 MOD
 * [OUTPUT]: 不带贴图的可写副本，目录内容的快照，预览后确认和撤销
 * [POS]: 导入与合并测试共用的操作
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use openbrf_studio::{
    Catalog,
    transfer::{Plan, Request, transfer},
};
use serde_json::json;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// 本机缺少样本时跳过。CI 用 `OPENBRF_CORPUS_REQUIRED` 列出必须存在的。
pub fn sample(path: &str, group: &str) -> Option<PathBuf> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".local")
        .join(path);
    if file.exists() {
        return Some(file);
    }
    let required = std::env::var("OPENBRF_CORPUS_REQUIRED").unwrap_or_default();
    assert!(!required.split(',').any(|n| n == group), "缺少样本 {path}");
    eprintln!("跳过，缺少 {path}，见 scripts/AGENTS.md");
    None
}

pub fn writable(name: &str) -> Option<tempfile::TempDir> {
    let source = sample(&format!("corpus/{name}"), name)?;
    let dir = tempfile::tempdir().unwrap();
    for folder in ["", "Resource", "Data"] {
        let target = dir.path().join(folder);
        fs::create_dir_all(&target).unwrap();
        for file in fs::read_dir(source.join(folder)).into_iter().flatten() {
            let file = file.unwrap().path();
            if file.is_file() {
                fs::copy(&file, target.join(file.file_name().unwrap())).unwrap();
            }
        }
    }
    // 语料不含这个文件，原版的内容很长，这里只要结构
    let bodies = dir.path().join("Data/skeleton_bodies.xml");
    fs::write(
        bodies,
        "<?xml version=\"1.0\"?>\n<Skeletons>\n</Skeletons>\n",
    )
    .unwrap();
    Some(dir)
}

/// 每个文件的内容，不含撤销记录。
pub fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let inner = path.strip_prefix(root).unwrap();
            if inner.iter().any(|c| c == ".openbrf-studio") {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = inner.to_string_lossy().replace('\\', "/");
                out.insert(name, fs::read(path).unwrap());
            }
        }
    }
    out
}

pub fn changed(
    before: &BTreeMap<String, Vec<u8>>,
    after: &BTreeMap<String, Vec<u8>>,
) -> Vec<String> {
    let names = before
        .keys()
        .chain(after.keys().filter(|k| !before.contains_key(*k)));
    names
        .filter(|k| before.get(*k) != after.get(*k))
        .cloned()
        .collect()
}

/// 先预览，再用返回的 token 写入。
pub fn apply(c: &Catalog, request: &Request) -> anyhow::Result<Plan> {
    let plan = transfer(c, request, None)?;
    transfer(c, request, json!(plan)["token"].as_str())
}

pub fn undo(root: &Path) {
    let c = Catalog::open(root, None).unwrap();
    let request: Request = serde_json::from_value(json!({"op": "undo"})).unwrap();
    apply(&c, &request).unwrap();
}
