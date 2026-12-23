/*
 * [INPUT]: 合成 DXT1、同名本体文件和隔离的 MOD
 * [OUTPUT]: 优先级、反查、深度检测及原尺寸 PNG 导出断言
 * [POS]: 贴图索引和输出的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod support;
use openbrf_studio::Catalog;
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
    assert!(pixels.chunks_exact(4).all(|v| v == [255, 0, 0, 255]));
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
