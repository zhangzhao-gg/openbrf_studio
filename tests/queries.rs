/*
 * [INPUT]: 合成 MOD 与命令行入口
 * [OUTPUT]: 查询、反查、网格形变及错误协议的断言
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
