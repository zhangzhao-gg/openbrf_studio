/*
 * [INPUT]: BRF 二进制流
 * [OUTPUT]: 资源记录和按需解码的网格
 * [POS]: 解析库的模型读取层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! BRF 只读解析。索引只保存网格偏移，选中时才读取顶点。
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Serialize, Debug)]
pub struct Mesh {
    pub name: String,
    pub material: String,
    pub vertices: u32,
    pub triangles: u32,
    pub bones: u32,
    pub morphs: u32,
    #[serde(skip)]
    offset: usize,
    #[serde(skip)]
    length: usize,
    #[serde(skip)]
    stride: usize,
}

#[derive(Serialize, Debug)]
pub struct Material {
    pub name: String,
    pub shader: String,
    pub maps: [String; 5],
    pub flags: u32,
}

#[derive(Default, Debug)]
pub struct Bank {
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<String>,
}

#[derive(Default, Serialize)]
pub struct Geometry {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uv: Vec<f32>,
    pub indices: Vec<u32>,
}

struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self.0.split_at_checked(n).context("BRF 记录截断")?;
        self.0 = tail;
        Ok(head)
    }
    fn int(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into()?))
    }
    fn text(&mut self) -> Result<String> {
        let n = self.int()? as usize;
        ensure!(n <= 4096, "BRF 名称长度异常");
        let bytes = self.take(n)?;
        let name = match std::str::from_utf8(bytes) {
            Ok(s) => s.into(),
            Err(_) => encoding_rs::WINDOWS_1252.decode(bytes).0,
        };
        Ok(name.trim_end_matches('\0').to_owned())
    }
    fn table(&mut self, width: usize) -> Result<u32> {
        let n = self.int()?;
        self.take((n as usize).checked_mul(width).context("记录过长")?)?;
        Ok(n)
    }
    fn body(&mut self, depth: u8) -> Result<()> {
        ensure!(depth < 32, "碰撞体嵌套过深");
        match self.text()?.as_str() {
            "composite" => {
                for _ in 0..self.int()? {
                    self.body(depth + 1)?;
                }
            }
            "sphere" => {
                self.take(20)?;
            }
            "capsule" => {
                self.take(32)?;
            }
            "face" => {
                self.table(12)?;
                self.take(4)?;
            }
            "manifold" => {
                self.table(12)?;
                for _ in 0..self.int()? {
                    self.take(8)?;
                    self.table(4)?;
                }
            }
            other => bail!("未知碰撞体 {other}"),
        }
        Ok(())
    }
    fn mesh(&mut self, name: String, warband: bool, size: usize) -> Result<Mesh> {
        let flags = self.int()?;
        let stride = match (warband, flags & 0x10000 != 0) {
            (false, _) => 36,
            (true, true) => 41,
            (true, false) => 28,
        };
        let material = self.text()?;
        let offset = size - self.0.len();
        self.table(12)?;
        let (bones, morphs) = self.skip_frames()?;
        let vertices = self.table(stride)?;
        let triangles = self.table(12)?;
        Ok(Mesh {
            name,
            material,
            vertices,
            triangles,
            bones,
            morphs,
            offset,
            length: size - self.0.len() - offset,
            stride,
        })
    }
    fn skip_frames(&mut self) -> Result<(u32, u32)> {
        let bones = self.int()?;
        for _ in 0..bones {
            self.take(4)?;
            self.table(8)?;
        }
        let morphs = self.int()?;
        for _ in 0..morphs {
            self.take(4)?;
            self.table(12)?;
            self.table(12)?;
        }
        Ok((bones, morphs))
    }
    fn skip_record(&mut self, kind: &str) -> Result<()> {
        match kind {
            "body" => self.body(0)?,
            "skeleton" => {
                for _ in 0..self.int()? {
                    self.take(4)?;
                    self.text()?;
                    self.take(52)?;
                }
            }
            "skeleton_anim" => {
                for _ in 0..self.int()? {
                    self.table(20)?;
                }
                self.table(16)?;
            }
            "shader" => {
                self.take(8)?;
                self.text()?;
                for _ in 0..self.int()? {
                    self.text()?;
                }
                self.table(16)?;
            }
            _ => bail!("未知 BRF 区段 {kind}"),
        }
        Ok(())
    }
}

pub fn parse(bytes: &[u8]) -> Result<Bank> {
    let mut r = Reader(bytes);
    let mut bank = Bank::default();
    let mut warband = false;
    loop {
        let kind = r.text()?;
        let kind = kind.trim();
        if kind == "end" {
            ensure!(r.0.is_empty(), "BRF 末尾有额外字节");
            return Ok(bank);
        }
        if kind == "rfver" {
            ensure!(r.int()? == 1, "未知 BRF 版本");
            warband = true;
            continue;
        }
        for _ in 0..r.int()? {
            let name = r.text()?;
            match kind {
                "mesh" => bank.meshes.push(r.mesh(name, warband, bytes.len())?),
                "texture" => {
                    r.take(4)?;
                    bank.textures.push(name);
                }
                "material" => {
                    let flags = r.int()?;
                    let shader = r.text()?;
                    let maps = [r.text()?, r.text()?, r.text()?, r.text()?, r.text()?];
                    r.take(16)?;
                    bank.materials.push(Material {
                        name,
                        shader,
                        maps,
                        flags,
                    });
                }
                _ => r.skip_record(kind)?,
            }
        }
    }
}

fn floats(bytes: &[u8], dst: &mut Vec<f32>) -> Result<()> {
    for part in bytes.chunks_exact(4) {
        let v = f32::from_le_bytes(part.try_into()?);
        ensure!(v.is_finite(), "非有限坐标");
        dst.push(v);
    }
    Ok(())
}

impl Mesh {
    pub fn geometry(&self, path: &Path) -> Result<Geometry> {
        let mut file = std::fs::File::open(path)?;
        file.seek(SeekFrom::Start(self.offset as u64))?;
        let mut bytes = vec![0; self.length];
        file.read_exact(&mut bytes)?;
        self.decode(&bytes)
    }

    fn decode(&self, bytes: &[u8]) -> Result<Geometry> {
        let mut r = Reader(bytes);
        let n = r.int()? as usize;
        let points = r.take(n * 12)?;
        r.skip_frames()?;
        ensure!(r.int()? == self.vertices, "网格已改变，请重新载入");
        let mut geo = Geometry::default();
        for _ in 0..self.vertices {
            let idx = r.int()? as usize;
            ensure!(idx < n, "位置索引越界");
            floats(&points[idx * 12..idx * 12 + 12], &mut geo.positions)?;
            r.take(4)?;
            floats(r.take(12)?, &mut geo.normals)?;
            if self.stride == 41 {
                r.take(13)?;
            }
            floats(r.take(8)?, &mut geo.uv)?;
            if self.stride == 36 {
                r.take(8)?;
            }
        }
        ensure!(r.int()? == self.triangles, "面数已改变，请重新载入");
        for _ in 0..self.triangles * 3 {
            let idx = r.int()?;
            ensure!(idx < self.vertices, "三角面索引越界");
            geo.indices.push(idx);
        }
        Ok(geo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_truncated_input() {
        let end = b"\x03\0\0\0end";
        assert!(parse(end).is_ok());
        for i in 0..end.len() {
            assert!(parse(&end[..i]).is_err());
        }
    }
    #[test]
    fn reads_texture() {
        let bank =
            parse(b"\x07\0\0\0texture\x01\0\0\0\x05\0\0\0a.dds\0\0\0\0\x03\0\0\0end").unwrap();
        assert_eq!(bank.textures, ["a.dds"]);
    }

    #[test]
    fn decodes_shared_positions_and_checks_indices() {
        // 两个顶点共享位置，但各有自己的 UV。
        let mut data = vec![];
        for word in [1, 1.0f32.to_bits(), 0, 0, 0, 0, 2] {
            data.extend(word.to_le_bytes());
        }
        for u in [0.0f32, 1.0] {
            for word in [0, 0, 0, 0, 1.0f32.to_bits(), u.to_bits(), 0] {
                data.extend(word.to_le_bytes());
            }
        }
        for word in [1u32, 0, 1, 0] {
            data.extend(word.to_le_bytes());
        }
        let mesh = Mesh {
            name: "sample".into(),
            material: "cloth".into(),
            vertices: 2,
            triangles: 1,
            bones: 0,
            morphs: 0,
            offset: 0,
            length: data.len(),
            stride: 28,
        };
        let g = mesh.decode(&data).unwrap();
        assert_eq!(g.positions, [1., 0., 0., 1., 0., 0.]);
        assert_eq!(g.uv, [0., 0., 1., 0.]);
        assert_eq!(g.indices, [0, 1, 0]);
        let last = data.len() - 4;
        data[last] = 2;
        assert!(mesh.decode(&data).is_err());
    }
}
