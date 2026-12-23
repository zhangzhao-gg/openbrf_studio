/*
 * [INPUT]: 临时 BRF、外部变更与修改命令
 * [OUTPUT]: 计划、备份、回退、冲突与路径保护的集成断言
 * [POS]: 覆盖桌面和 Agent 共用的文件写入边界
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod support;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const SET: &[&str] = &["assign", "--mesh", "triangle", "--to", "deep_blue"];
const MOVE: &[&str] = &[
    "transform",
    "--mesh",
    "triangle",
    "--offset",
    "-3,0,2",
    "--scale",
    "2",
    "--rotate",
    "0,0,90",
];

struct Mod(tempfile::TempDir);
impl Mod {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        support::fixture(dir.path());
        Self(dir)
    }
    fn root(&self) -> &Path {
        self.0.path()
    }
    fn path(&self) -> PathBuf {
        self.root().join("Resource/example.brf")
    }
    fn bytes(&self) -> Vec<u8> {
        fs::read(self.path()).unwrap()
    }
    fn invoke(&self, args: &[&str], ok: bool) -> Value {
        let p = support::invoke(self.root(), args);
        assert_eq!(p.status.success(), ok, "{p:?}");
        serde_json::from_slice(if ok { &p.stdout } else { &p.stderr }).unwrap()
    }
    fn edit(&self, op: &[&str], token: Option<&str>, ok: bool) -> Value {
        let mut args = vec!["edit", "--archive", "example.brf"];
        args.extend_from_slice(op);
        if let Some(t) = token {
            args.extend(["--apply", t]);
        }
        self.invoke(&args, ok)
    }
    fn apply(&self, op: &[&str]) -> Value {
        let plan = self.edit(op, None, true);
        assert_eq!(plan["applied"], false);
        let result = self.edit(op, plan["token"].as_str(), true);
        assert_eq!(result["applied"], true);
        assert_eq!(result["token"], plan["token"]);
        result
    }
}

#[test]
fn preview_has_no_side_effects_and_binds_the_request() {
    let m = Mod::new();
    let original = m.bytes();
    let plan = m.edit(SET, None, true);
    assert_eq!(plan["difference"]["before"], "red");
    assert_eq!(plan["impact"]["meshes"], json!([0]));
    m.edit(MOVE, plan["token"].as_str(), false);
    assert_eq!(original, m.bytes());
    assert!(!m.root().join("Resource/.openbrf-studio").exists());
}

#[test]
fn tracks_each_edit_and_restores_exact_bytes() {
    let m = Mod::new();
    let original = m.bytes();
    let first = m.apply(SET);
    assert_eq!(
        fs::read(m.root().join(first["backup"].as_str().unwrap())).unwrap(),
        original
    );
    let geometry = m.invoke(&["geometry", "triangle"], true);
    assert_eq!(geometry["trace"]["mesh"]["material"], "deep_blue");
    m.apply(MOVE);
    let g = m.invoke(&["geometry", "triangle", "--frame", "1"], true);
    assert_eq!(g["geometry"]["positions"][5], 3.5);
    assert!((g["geometry"]["normals"][0].as_f64().unwrap() + 1.).abs() < 1e-5);
    let change = &[
        "retexture",
        "--material",
        "red",
        "--slot",
        "diffuse",
        "--to",
        "none",
    ];
    m.apply(change);
    for field in ["diffuse", "geometry", "material"] {
        let undo = m.apply(&["revert"]);
        assert_eq!(undo["difference"]["field"], field);
    }
    assert_eq!(m.bytes(), original);
    m.edit(&["revert"], None, false);
}

#[test]
fn rejects_external_changes_and_damaged_backups() {
    let m = Mod::new();
    let plan = m.edit(SET, None, true);
    m.apply(MOVE);
    let updated = m.bytes();
    m.edit(SET, plan["token"].as_str(), false);
    let edit = m.apply(SET);
    let saved = m.bytes();
    let undo = m.edit(&["revert"], None, true);
    fs::write(m.path(), &updated).unwrap();
    m.edit(&["revert"], undo["token"].as_str(), false);
    assert_eq!(updated, m.bytes());
    fs::write(m.path(), &saved).unwrap();
    fs::write(m.root().join(edit["backup"].as_str().unwrap()), b"bad").unwrap();
    m.edit(&["revert"], None, false);
    assert_eq!(saved, m.bytes());
}

#[test]
fn refuses_base_files_and_invalid_targets() {
    let m = Mod::new();
    let file = m.root().join("CommonRes/base.brf");
    fs::copy(m.path(), &file).unwrap();
    fs::write(
        m.root().join("module.ini"),
        "load_resource = base\nload_mod_resource = example\n",
    )
    .unwrap();
    for name in ["base.brf", "../CommonRes/base.brf", "other.brf"] {
        let mut args = vec!["edit", "--archive", name];
        args.extend(SET);
        m.invoke(&args, false);
    }
    m.edit(
        &["transform", "--mesh", "triangle", "--scale", "0"],
        None,
        false,
    );
    m.edit(
        &["assign", "--mesh", "triangle", "--to", "absent"],
        None,
        false,
    );
    m.edit(
        &[
            "retexture",
            "--material",
            "red",
            "--slot",
            "normal",
            "--to",
            "missing",
        ],
        None,
        false,
    );
    assert_eq!(fs::read(file).unwrap(), m.bytes());
}

#[cfg(unix)]
#[test]
fn refuses_symlinked_archive_directories_and_backups() {
    use std::os::unix::fs::symlink;
    let m = Mod::new();
    let folder = m.root().join("Resource");
    let original = m.bytes();
    let plan = m.edit(SET, None, true);
    symlink(m.root().join("CommonRes"), folder.join(".openbrf-studio")).unwrap();
    m.edit(SET, plan["token"].as_str(), false);
    fs::rename(&folder, m.root().join("real")).unwrap();
    symlink(m.root().join("real"), &folder).unwrap();
    m.edit(SET, None, false);
    assert_eq!(m.bytes(), original);
}
