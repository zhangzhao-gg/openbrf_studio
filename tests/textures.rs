/*
 * [INPUT]: 合成 DXT1、同名本体文件和隔离的 MOD
 * [OUTPUT]: 优先级、序列缺帧、反查、并行检查与缓存失效及原尺寸 PNG 导出断言
 * [POS]: 贴图索引和输出的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod support;
use openbrf_studio::{
    Catalog,
    resources::{Scan, check_with_scan},
};
use serde_json::Value;
use std::{fs, path::Path};

fn dxt1(width: u32, height: u32, color: u16) -> Vec<u8> {
    let mut bytes = vec![0; 128];
    bytes[..4].copy_from_slice(b"DDS ");
    for (i, v) in [(4, 124), (12, height), (16, width), (76, 32), (80, 4)] {
        bytes[i..i + 4].copy_from_slice(&v.to_le_bytes());
    }
    bytes[84..88].copy_from_slice(b"DXT1");
    let mut block = [0; 8];
    block[..2].copy_from_slice(&color.to_le_bytes());
    bytes.extend(block.repeat((width.div_ceil(4) * height.div_ceil(4)) as usize));
    bytes
}

fn definition(path: &Path) {
    let mut brf = fs::read(path).unwrap();
    brf.truncate(brf.len() - 7);
    brf.extend(b"\x07\0\0\0texture\x01\0\0\0\x07\0\0\0red.dds\x09\0\0\0\x03\0\0\0end");
    fs::write(path, brf).unwrap();
}

#[test]
fn a_local_file_overrides_base_without_hiding_the_original() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let game = root.join("game");
    let module = root.join("mod");
    fs::create_dir_all(game.join("CommonRes")).unwrap();
    fs::create_dir_all(game.join("Textures")).unwrap();
    fs::create_dir_all(&module).unwrap();
    support::fixture(&module);
    fs::write(game.join("Textures/red.dds"), dxt1(4, 4, 31)).unwrap();
    fs::write(module.join("Textures/RED.DDS"), dxt1(4, 4, 0xf800)).unwrap();
    definition(&module.join("Resource/example.brf"));
    let c = Catalog::open(&module, Some(&game)).unwrap();
    assert_eq!(c.summary.texture_count, 1);
    assert_eq!(c.summary.dds_count, 2);
    assert_eq!(c.images[0].flags, Some(9));
    assert_eq!(c.images[0].provider, Some("mod"));
    assert_eq!(c.images[1].provider, Some("base"));
    assert!(c.image_id("red").is_err());
    assert_eq!(&c.texture(0, "red").unwrap()[8..12], &[255, 0, 0, 255]);
    assert_eq!(&c.image_pixels(1, false).unwrap()[8..12], &[0, 0, 255, 255]);
}

#[test]
fn exports_full_size_even_when_preview_is_reduced() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    support::fixture(root);
    fs::write(root.join("Textures/red.dds"), dxt1(5000, 6, 0xf800)).unwrap();
    let c = Catalog::open(root, Some(root)).unwrap();
    let buf = c.image_pixels(0, false).unwrap();
    assert_eq!(buf.len(), 8 + 2500 * 3 * 4);
    let file = root.join("out.png");
    let args = ["texture", "red", "--out", file.to_str().unwrap()];
    let result = support::invoke(root, &args);
    assert!(result.status.success());
    let info: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(info["info"]["width"], 5000);
    let original = fs::read(&file).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&original))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let dims = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((dims.width, dims.height), (5000, 6));
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|v| *v == [255, 0, 0, 255])
    );
    assert!(!support::invoke(root, &args).status.success());
    assert_eq!(original, fs::read(file).unwrap());
}

#[test]
fn deep_check_reports_a_broken_unregistered_file() {
    let dir = tempfile::tempdir().unwrap();
    support::fixture(dir.path());
    fs::write(dir.path().join("Textures/broken.dds"), b"oops").unwrap();
    let result = support::invoke(dir.path(), &["check", "--deep"]);
    let report: Value = serde_json::from_slice(&result.stdout).unwrap();
    assert!(
        report["issues"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["type"] == "texture" && i["file"] == "broken.dds")
    );
}

fn deep_report(c: &Catalog, reused: usize) -> Value {
    let scan = Scan::default();
    let report = check_with_scan(c, Some(&scan)).unwrap();
    let progress = scan.progress();
    assert_eq!(progress["done"], progress["total"]);
    assert_eq!(progress["reused"], reused);
    report
}

#[test]
fn deep_check_reuses_only_unchanged_successes_in_the_same_index() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    support::fixture(root);
    let dds = root.join("Textures/red.dds");
    let brf = root.join("Resource/example.brf");
    let valid = dxt1(4, 4, 31);
    fs::write(&dds, &valid).unwrap();
    let c = Catalog::open(root, Some(root)).unwrap();
    let first = deep_report(&c, 0);
    assert_eq!(deep_report(&c, 2), first);
    fs::write(&dds, b"broken").unwrap();
    let broken = deep_report(&c, 1);
    assert_eq!(broken["issues"][0]["type"], "texture");
    assert_eq!(deep_report(&c, 1), broken);
    fs::write(&dds, valid).unwrap();
    assert_eq!(deep_report(&c, 1), first);
    let fresh = Catalog::open(root, Some(root)).unwrap();
    assert_eq!(deep_report(&fresh, 0), first);
    fs::remove_file(brf).unwrap();
    assert_eq!(deep_report(&c, 1)["issues"][0]["type"], "geometry");
}

#[test]
fn cancelled_scan_can_retry_and_parallel_failures_keep_index_order() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    support::fixture(root);
    for n in 0..32 {
        fs::write(root.join(format!("Textures/{n}.dds")), b"oops").unwrap();
    }
    let c = Catalog::open(root, Some(root)).unwrap();
    let scan = Scan::default();
    scan.cancel();
    assert!(check_with_scan(&c, Some(&scan)).is_err());
    assert_eq!(scan.progress()["done"], 0);
    let report = deep_report(&c, 0);
    let issues = report["issues"].as_array().unwrap();
    assert_eq!(issues[0]["type"], "missing_dds");
    assert_eq!(issues.len(), 33);
    for (i, issue) in issues[1..].iter().enumerate() {
        assert_eq!(issue["type"], "texture");
        assert_eq!(issue["index"], i);
    }
    assert_eq!(deep_report(&c, 1), report);
}

fn animated(root: &Path, omit: Option<usize>) {
    support::fixture(root);
    let path = root.join("Resource/example.brf");
    let mut brf = fs::read(&path).unwrap();
    brf.truncate(brf.len() - 7);
    brf.extend(b"\x07\0\0\0texture\x01\0\0\0\x03\0\0\0red");
    brf.extend(0x01000004_u32.to_le_bytes());
    brf.extend(b"\x03\0\0\0end");
    fs::write(path, brf).unwrap();
    for (frame, color) in [0xf800, 0x07e0, 0x001f, 0xffff].into_iter().enumerate() {
        if omit != Some(frame) {
            fs::write(
                root.join(format!("Textures/RED_{frame}.dds")),
                dxt1(4, 4, color),
            )
            .unwrap();
        }
    }
}

#[test]
fn animated_texture_selects_and_exports_indexed_frames() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    animated(root, None);
    let c = Catalog::open(root, Some(root)).unwrap();
    let id = c.image_id("red").unwrap();
    assert_eq!(c.images[id].frames.len(), 4);
    assert_eq!(c.summary.dds_count, 4);
    assert_eq!(
        c.trace(0).unwrap().materials[0].maps[0].file.as_deref(),
        Some("RED_0.dds")
    );
    assert_eq!(&c.texture(0, "red").unwrap()[8..12], &[255, 0, 0, 255]);
    let material = c.materials().nth(1).unwrap();
    let found = c.image_named(material.source, &material.record.maps[0]);
    assert_eq!(found, Some(id));
    let second = c.image_frame(id, 1).unwrap();
    assert_eq!(
        &c.image_pixels(second, false).unwrap()[8..12],
        &[0, 255, 0, 255]
    );
    assert!(c.image_frame(id, 4).is_err());
    assert!(c.image_frame(second, 1).is_err());
    let path = root.join("blue.png");
    let cmd = support::invoke(
        root,
        &[
            "texture",
            "red",
            "--frame",
            "2",
            "--out",
            path.to_str().unwrap(),
        ],
    );
    assert!(cmd.status.success());
    let result: Value = serde_json::from_slice(&cmd.stdout).unwrap();
    assert_eq!(result["frame_count"], 4);
    assert_eq!(result["image"]["file"], "RED_2.dds");
    let mut reader = png::Decoder::new(std::io::Cursor::new(fs::read(path).unwrap()))
        .read_info()
        .unwrap();
    let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
    reader.next_frame(&mut bytes).unwrap();
    assert_eq!(&bytes[..4], &[0, 0, 255, 255]);
    let users = support::invoke(root, &["uses", "texture", "RED_2.dds"]);
    let usage: Value = serde_json::from_slice(&users.stdout).unwrap();
    assert_eq!(usage["materials"][0]["name"], "red");
    let report = openbrf_studio::resources::check(&c, true).unwrap();
    assert_eq!(report["issue_count"], 0);
}

#[test]
fn missing_sequence_frames_keep_their_number() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    animated(root, Some(0));
    let c = Catalog::open(root, Some(root)).unwrap();
    let id = c.image_id("red").unwrap();
    assert!(c.image_frame(id, 0).is_err());
    assert_eq!(c.image_frame(id, 1).unwrap(), c.image_id("red_1").unwrap());
    let report = openbrf_studio::resources::check(&c, true).unwrap();
    assert_eq!(report["issue_count"], 1);
    assert_eq!(report["issues"][0]["type"], "missing_frame");
    assert_eq!(report["issues"][0]["frame"], 0);
    let cmd = support::invoke(
        root,
        &[
            "edit",
            "--archive",
            "example.brf",
            "retexture",
            "--material",
            "deep_blue",
            "--slot",
            "normal",
            "--to",
            "red",
        ],
    );
    assert!(!cmd.status.success());
    assert!(String::from_utf8_lossy(&cmd.stderr).contains("缺帧"));
}
