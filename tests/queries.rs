/*
 * [INPUT]: 合成 MOD 与命令行入口
 * [OUTPUT]: Skill、常驻服务刷新与更新隔离、批量检查、反查、网格形变及错误协议的断言
 * [POS]: 面向 Agent 的命令行契约测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod support;
use serde_json::{Value, json};

#[test]
fn queries_share_the_same_indices() {
    let dir = tempfile::tempdir().unwrap();
    support::fixture(dir.path());
    let query = |args: &[&str]| -> Value {
        let res = support::invoke(dir.path(), args);
        assert!(
            res.status.success(),
            "{}",
            String::from_utf8_lossy(&res.stderr)
        );
        serde_json::from_slice(&res.stdout).unwrap()
    };
    assert_eq!(query(&["scan"])["mesh_count"], 1);
    assert_eq!(query(&["list", "meshes", "RED"])[0]["index"], 0);
    assert_eq!(
        query(&["list", "materials", "blue"])[0]["name"],
        "deep_blue"
    );
    let geo = query(&["geometry", "#0", "--frame", "1"]);
    assert_eq!(geo["geometry"]["positions"][5], 0.75);
    assert_eq!(geo["geometry"]["indices"], json!([0, 1, 2]));
    assert_eq!(geo["trace"]["materials"][0]["maps"][0]["name"], "red");
    for (kind, name) in [
        ("material", "RED"),
        ("texture", "red.DDS"),
        ("mesh", "triangle"),
    ] {
        assert_eq!(query(&["uses", kind, name])["meshes"][0]["index"], 0);
    }
    assert_eq!(
        query(&["check", "--deep"])["issues"][0]["type"],
        "missing_dds"
    );
}

#[test]
fn missing_mesh_is_a_structured_error() {
    let dir = tempfile::tempdir().unwrap();
    support::fixture(dir.path());
    let res = support::invoke(dir.path(), &["trace", "absent"]);
    assert_eq!(res.status.code(), Some(1));
    assert!(res.stdout.is_empty());
    assert!(serde_json::from_slice::<Value>(&res.stderr).unwrap()["error"].is_string());
}

#[test]
fn skill_is_portable_and_requires_no_project() {
    let res = std::process::Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
        .arg("--skill")
        .output()
        .unwrap();
    assert!(res.status.success());
    assert_eq!(
        res.stdout,
        include_bytes!("../skills/openbrf-studio/SKILL.md")
    );
    assert!(res.stderr.is_empty());
}

#[test]
fn inspect_preserves_mesh_ids_and_material_sources_without_geometry() {
    let dir = tempfile::tempdir().unwrap();
    support::fixture(dir.path());
    let res = support::invoke(
        dir.path(),
        &["inspect", "--mesh", "#0", "--mesh", "triangle", "--group"],
    );
    assert!(res.status.success());
    let rows: Vec<Value> = serde_json::from_slice(&res.stdout).unwrap();
    assert_eq!(rows.len(), 1);
    let row = &rows[0];
    assert_eq!(row["index"], 0);
    assert_eq!(row["mesh"]["material"], "red");
    assert_eq!(row["source"]["file"], "example.brf");
    assert_eq!(row["materials"][0]["maps"][0]["name"], "red");
    assert!(row.get("geometry").is_none());
    let fail = support::invoke(
        dir.path(),
        &["inspect", "--mesh", "triangle", "--mesh", "#99"],
    );
    assert_eq!(fail.status.code(), Some(1));
    assert!(fail.stdout.is_empty());
}

#[test]
fn same_name_parts_keep_distinct_materials_in_one_archive_and_lod() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    support::fixture(root);
    support::archive(
        &root.join("Resource/example.brf"),
        &[
            ("coat.2", "red"),
            ("coat", "red"),
            ("coat", "deep_blue"),
            ("coat.2", "deep_blue"),
            ("coat.lod1", "red"),
            ("coat.2.lod1", "red"),
        ],
    );
    support::archive(&root.join("Resource/other.brf"), &[("coat", "red")]);
    std::fs::write(
        root.join("module.ini"),
        "load_mod_resource = example\nload_mod_resource = other\n",
    )
    .unwrap();
    let c = openbrf_studio::Catalog::open(root, Some(root)).unwrap();
    assert_eq!(c.roster.mesh_parts("coat"), &[0, 1, 2, 3]);
    assert_eq!(c.roster.mesh_parts("coat.2"), &[0, 3]);
    let inspect = |args: &[&str]| support::invoke(root, args);
    let named = inspect(&[
        "inspect",
        "--mesh",
        "coat",
        "--group",
        "--archive",
        "example.brf",
    ]);
    let by_id = inspect(&["inspect", "--mesh", "#3", "--group"]);
    let rows: Vec<Value> = serde_json::from_slice(&named.stdout).unwrap();
    assert_eq!(named.stdout, by_id.stdout);
    assert_eq!(rows.len(), 4);
    assert_eq!(rows[0]["mesh"]["material"], "red");
    assert_eq!(rows[1]["mesh"]["material"], "deep_blue");
    assert!(
        !inspect(&["inspect", "--mesh", "coat", "--group"])
            .status
            .success()
    );
    assert!(
        !inspect(&["inspect", "--mesh", "coat", "--archive", "example.brf"])
            .status
            .success()
    );
}

#[test]
fn serve_refreshes_projects_and_keeps_updates_separate() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};
    let dir = tempfile::tempdir().unwrap();
    let module = dir.path().join("mod");
    let game = dir.path().join("game");
    std::fs::create_dir_all(&module).unwrap();
    std::fs::create_dir_all(game.join("CommonRes")).unwrap();
    support::fixture(&module);
    let mut child = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
        .env("WARBAND_DIR", &game)
        .arg("--module")
        .arg(&module)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut call = |tool: &str, arguments: Value| -> Value {
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":arguments}});
        writeln!(input, "{request}").unwrap();
        let reply: Value = serde_json::from_str(&output.next().unwrap().unwrap()).unwrap();
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let scan = json!({"args":["scan"]});
    let first = call("query", scan.clone());
    assert_eq!(first["game_found"], false);
    assert_eq!(first["mesh_count"], 1);
    std::fs::write(module.join("module.ini"), "load_mod_resource = missing\n").unwrap();
    let batch = call(
        "query",
        json!({"batch":[["scan"],["update","check"],["scan"]]}),
    );
    assert_eq!(batch[0]["mesh_count"], 0);
    assert!(batch[1]["error"].as_str().unwrap().contains("终端"));
    assert_eq!(batch[0], batch[2]);
    assert!(call("write", scan)["error"].is_string());
    assert!(
        call(
            "query",
            json!({"args":["texture","red","--out",module.join("red.png")]})
        )["error"]
            .as_str()
            .unwrap()
            .contains("只读")
    );
    assert!(!module.join("red.png").exists());
    drop(input);
    assert!(child.wait().unwrap().success());
}
