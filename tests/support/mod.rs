/*
 * [INPUT]: 临时目录和内置的三角形数据
 * [OUTPUT]: MOD 目录、两个材质定义及一份可检查的 BRF
 * [POS]: 集成测试共用的合成资源
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

#[derive(Default)]
struct Brf(Vec<u8>);
impl Brf {
    fn words(&mut self, values: &[u32]) {
        self.0.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    }
    fn text(&mut self, name: &str) {
        self.words(&[name.len() as u32]);
        self.0.extend(name.as_bytes());
    }
    fn points(&mut self, height: f32) {
        self.words(&[3]);
        for p in [-0.8f32, 0., -0.5, 0., 0., height, 0.8, 0., -0.5] {
            self.words(&[p.to_bits()]);
        }
    }
    fn mesh(&mut self, name: &str, material: &str) {
        self.text(name);
        self.words(&[0]);
        self.text(material);
        self.points(0.5);
        self.words(&[0, 1, 10]);
        self.points(0.75);
        self.words(&[0, 3]);
        for i in 0..3 {
            self.words(&[i, 0xffff_ffff, 0, 1.0f32.to_bits(), 0, 0, 0]);
        }
        self.words(&[1, 0, 1, 2]);
    }
    fn materials(&mut self) {
        self.text("material");
        self.words(&[2]);
        for name in ["red", "deep_blue"] {
            self.text(name);
            self.words(&[0]);
            for term in ["simple_shader", name, "none", "none", "none", "none"] {
                self.text(term);
            }
            self.words(&[0; 4]);
        }
    }
}

pub fn fixture(root: &Path) {
    fs::create_dir(root.join("CommonRes")).unwrap();
    fs::create_dir(root.join("Resource")).unwrap();
    fs::create_dir(root.join("Textures")).unwrap();
    fs::write(root.join("module.ini"), "load_mod_resource = example\n").unwrap();
    archive(&root.join("Resource/example.brf"), &[("triangle", "red")]);
}

pub fn archive(path: &Path, parts: &[(&str, &str)]) {
    let mut brf = Brf::default();
    brf.text("rfver");
    brf.words(&[1]);
    brf.text("mesh");
    brf.words(&[parts.len() as u32]);
    for &(name, material) in parts {
        brf.mesh(name, material);
    }
    brf.materials();
    brf.text("end");
    fs::write(path, brf.0).unwrap();
}

pub fn invoke(root: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
        .arg("--module")
        .arg(root)
        .arg("--game")
        .arg(root)
        .arg("--json")
        .args(args)
        .output()
        .unwrap()
}
