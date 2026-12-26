/*
 * [INPUT]: 两个合成 MOD、CLI 与资源计划
 * [OUTPUT]: 剪贴、动画补齐、去重、重映射、写入与撤销的端到端断言
 * [POS]: 真实文件系统中的资源编辑回归测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

mod support;
use openbrf_studio::{
    Catalog,
    transfer::{Plan, Request, transfer},
};
use serde_json::{Value, json};
use std::{fs, path::Path};
use tempfile::{TempDir, tempdir};

fn module() -> TempDir {
    let t = tempdir().unwrap();
    support::fixture(t.path());
    t
}
fn catalog(root: &Path) -> Catalog {
    Catalog::open(root, Some(root)).unwrap()
}
fn plan(root: &Path, args: &Value, token: Option<&str>) -> anyhow::Result<Plan> {
    let r: Request = serde_json::from_value(args.clone())?;
    transfer(&catalog(root), &r, token)
}
fn save(root: &Path, args: Value) -> Plan {
    let preview = plan(root, &args, None).unwrap();
    assert!(!preview.applied);
    let done = plan(root, &args, Some(&preview.token)).unwrap();
    assert!(done.applied);
    done
}
#[test]
fn cli_new_is_confirmed_and_reversible() {
    let m = module();
    let root = m.path();
    let ini = fs::read(root.join("module.ini")).unwrap();
    let request = r#"{"op":"new","archive":"kit.brf"}"#;
    let out = support::invoke(root, &["transfer", "--request", request]);
    assert!(out.status.success(), "{:?}", out.stderr);
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(!root.join("Resource/.openbrf-studio").exists());
    assert!(
        support::invoke(
            root,
            &[
                "transfer",
                "--request",
                request,
                "--apply",
                v["token"].as_str().unwrap()
            ]
        )
        .status
        .success()
    );
    let file = root.join("Resource/kit.brf");
    assert_eq!(&fs::read(&file).unwrap()[4..10], b"rfver ");
    save(root, json!({"op":"undo"}));
    assert!(!file.exists());
    assert_eq!(fs::read(root.join("module.ini")).unwrap(), ini);
    save(root, json!({"op":"redo"}));
    assert!(file.exists());
}
#[test]
fn full_copy_conflicts_remap_every_link_and_reimport_reuses() {
    let src = module();
    let dst = module();
    let d = dst.path();
    let s = src.path();
    fs::write(s.join("Textures/red.dds"), b"source").unwrap();
    fs::write(d.join("Textures/red.dds"), b"destination").unwrap();
    let req = json!({"op":"full","archive":"kit.brf","create":true,"source":s,"source_game":s,"pick":{"meshes":[0]}});
    let p = plan(d, &req, None).unwrap();
    fs::write(s.join("Textures/red.dds"), b"changed").unwrap();
    assert!(plan(d, &req, Some(&p.token)).is_err());
    assert!(!d.join("Resource/kit.brf").exists());
    save(d, req);
    let c = catalog(d);
    let trace = c.trace(1).unwrap();
    assert_eq!(trace.mesh.name, "studio1_triangle");
    assert_eq!(trace.mesh.material, "studio1_red");
    assert_eq!(
        trace.materials[0].maps[0].file.as_deref(),
        Some("studio1_red.dds")
    );
    assert_eq!(
        c.frame(1, 1).unwrap().positions,
        catalog(s).frame(0, 1).unwrap().positions
    );
    assert_eq!(
        fs::read(d.join("Textures/red.dds")).unwrap(),
        b"destination"
    );
    let again =
        json!({"op":"full","archive":"kit.brf","source":s,"source_game":s,"pick":{"meshes":[0]}});
    assert!(plan(d, &again, None).unwrap().files.is_empty());
    let changed = d.join("Textures/studio1_red.dds");
    fs::write(&changed, b"manual edit").unwrap();
    assert!(plan(d, &json!({"op":"undo"}), None).is_err());
    fs::write(&changed, b"changed").unwrap();
    save(d, json!({"op":"undo"}));
    assert!(!changed.exists());
}
#[test]
fn local_move_and_cross_cut_wait_for_confirmation() {
    let s = module();
    let d = module();
    let path = s.path().join("Resource/example.brf");
    let original = fs::read(&path).unwrap();
    let req = json!({"op":"cut","source":s.path(),"source_game":s.path(),"archive":"example.brf","pick":{"meshes":[0]}});
    let _ = plan(d.path(), &req, None).unwrap();
    assert_eq!(fs::read(&path).unwrap(), original);
    save(d.path(), req);
    assert!(catalog(s.path()).meshes.is_empty());
    assert_eq!(catalog(d.path()).meshes.len(), 2);
    assert!(plan(d.path(), &json!({"op":"undo"}), None).is_err());
    save(
        d.path(),
        json!({"op":"undo","source":s.path(),"source_game":s.path()}),
    );
    assert_eq!(fs::read(&path).unwrap(), original);
    save(
        s.path(),
        json!({"op":"cut","archive":"kit.brf","create":true,"pick":{"meshes":[0]}}),
    );
    assert_eq!(catalog(s.path()).meshes[0].record.name, "triangle");
}
#[test]
fn material_rename_updates_mesh_and_protects_shared_data() {
    let m = module();
    let d = m.path();
    assert!(plan(d, &json!({"op":"delete","pick":{"materials":[1]}}), None).is_err());
    save(
        d,
        json!({"op":"rename","pick":{"materials":[1]},"name":"red_coat"}),
    );
    assert_eq!(catalog(d).meshes[0].record.material, "red_coat");
    save(
        d,
        json!({"op":"duplicate","archive":"example.brf","pick":{"meshes":[0]}}),
    );
    assert_eq!(catalog(d).meshes.len(), 2);
    save(d, json!({"op":"delete","pick":{"meshes":[1]}}));
    assert_eq!(catalog(d).meshes.len(), 1);
}
#[test]
fn material_obj_and_archive_roundtrip() {
    let m = module();
    let root = m.path();
    let mesh = root.join("hat.obj");
    fs::write(&mesh, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    save(
        root,
        json!({"op":"material","archive":"example.brf","name":"wool"}),
    );
    save(
        root,
        json!({"op":"update","pick":{"materials":[2]},"shader":"simple_shader","flags":9,"specular":[2.5,1.,1.,1.],"maps":["none","none","none","none","none"]}),
    );
    save(
        root,
        json!({"op":"obj","archive":"example.brf","file":mesh,"material":"wool","name":"hat"}),
    );
    let c = catalog(root);
    assert_eq!(c.geometry(1).unwrap().positions[3], -1.);
    assert_eq!(c.trace(1).unwrap().materials[0].flags, 9);
    save(
        root,
        json!({"op":"save_as","archive":"other.brf","name":"example.brf"}),
    );
    assert_eq!(
        fs::read(root.join("Resource/example.brf")).unwrap(),
        fs::read(root.join("Resource/other.brf")).unwrap()
    );
}
#[test]
fn rejects_unsafe_names_and_stale_source() {
    let m = module();
    let d = m.path();
    for name in [
        "../other.brf",
        "core_shaders.brf",
        "Example.BRF",
        "con.brf",
        "empty",
        "a b.brf",
    ] {
        assert!(plan(d, &json!({"op":"new","archive":name}), None).is_err());
    }
    assert!(
        plan(
            d,
            &json!({"op":"copy","stamp":"old","archive":"example.brf","pick":{"meshes":[0]}}),
            None
        )
        .is_err()
    );
}

#[test]
fn bare_item_default_and_explicit_body() {
    let m = module();
    let d = m.path();
    let items = "itemsfile version 3\n2\nitm_book Book Book 1 triangle 0 20 0 1 0 1 0 0 0 0 0 0 0 0 0\nitm_armor Armor Armor 1 triangle 0 13 0 1 0 1 0 0 0 0 0 0 0 0 0\n";
    fs::write(d.join("item_kinds1.txt"), items).unwrap();
    for (id, wearer, bare) in [
        ("0", None, true),
        ("0", Some("base"), false),
        ("1", Some("none"), true),
    ] {
        let mut args = vec!["item", id];
        if let Some(w) = wearer {
            args.extend(["--wearer", w]);
        }
        let output = support::invoke(d, &args);
        let v: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(v["outfit"]["bare"], bare);
        if bare {
            assert_eq!(v["outfit"]["parts"][0]["mesh"], 0);
            assert!(v["outfit"]["skeleton"].is_null());
            assert_eq!(v["outfit"]["parts"].as_array().unwrap().len(), 1);
        }
    }
}
#[test]
fn rollback_if_module_ini_cannot_be_replaced() {
    let t = module();
    let root = t.path();
    let ini = root.join("module.ini");
    let original = ini.metadata().unwrap().permissions();
    let mut perm = original.clone();
    perm.set_readonly(true);
    fs::set_permissions(&ini, perm).unwrap();
    let req = json!({"op":"new","archive":"blocked.brf"});
    let p = plan(root, &req, None).unwrap();
    let result = plan(root, &req, Some(&p.token));
    fs::set_permissions(&ini, original).unwrap();
    assert!(result.is_err());
    assert!(!root.join("Resource/blocked.brf").exists());
    assert!(plan(root, &json!({"op":"undo"}), None).is_err());
}

#[test]
fn existing_action_still_imports_a_missing_clip() {
    let (source, target) = (module(), module());
    let (src, dst) = (source.path(), target.path());
    let table = "1\n draw 0 0 1\n 1.5 clip 0 12 0\n";
    for root in [src, dst] {
        fs::write(root.join("actions.txt"), table).unwrap();
    }
    fs::write(src.join("Resource/example.brf"), single_bone_clip()).unwrap();
    let request = json!({"op":"action","source":src,"archive":"motions.brf",
                         "create":true,"pick":{"actions":[0]}});
    let file = dst.join("Resource/motions.brf");
    let preview = plan(dst, &request, None).unwrap();
    assert!(!file.exists());
    assert!(
        preview
            .files
            .iter()
            .any(|f| f.path == "Resource/motions.brf")
    );
    assert!(!preview.files.iter().any(|f| f.path == "actions.txt"));
    plan(dst, &request, Some(&preview.token)).unwrap();
    let clip = || catalog(dst).roster.actions[0].variants[0].clip;
    assert!(clip().is_some());
    assert_eq!(fs::read_to_string(dst.join("actions.txt")).unwrap(), table);
    save(dst, json!({"op":"undo"}));
    assert!(!file.exists() && clip().is_none());
    save(dst, json!({"op":"redo"}));
    assert!(file.exists() && clip().is_some());
}

/// 一个旋转关键帧，无平移。目标只缺这条动画。
fn single_bone_clip() -> Vec<u8> {
    let mut brf = vec![];
    let text = |out: &mut Vec<u8>, name: &str| {
        out.extend((name.len() as u32).to_le_bytes());
        out.extend(name.as_bytes());
    };
    text(&mut brf, "skeleton_anim");
    brf.extend(1u32.to_le_bytes());
    text(&mut brf, "clip");
    for word in [1, 1, 0, 0, 0, 0, 1f32.to_bits(), 0] {
        brf.extend(word.to_le_bytes());
    }
    text(&mut brf, "end");
    brf
}
