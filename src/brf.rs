/*
 * [INPUT]: BRF 二进制流
 * [OUTPUT]: 区段与记录边界、资源记录、分件与 LOD、可定位的引用字段、骨架、动作及按帧解码的网格
 * [POS]: 解析库的模型读取层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! BRF 解析。索引只保存网格偏移，选中时才读取顶点。
use anyhow::{Context, Result, bail, ensure};
use serde::Serialize;
mod archive;
pub(crate) use archive::{Archive, Record, encoded};
pub(crate) use groups::parse as family;
mod blend;
mod groups;
pub(crate) use groups::group_key;
pub use groups::{MeshFamily, MeshLevel};
mod rig;
mod transform;
pub use rig::{Animation, Bone, Clip, Skeleton};
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

#[derive(Serialize, Debug)]
pub struct Mesh {
    pub name: String,
    pub material: String,
    pub points: u32,
    pub vertices: u32,
    pub bounds: Option<Bounds>,
    pub triangles: u32,
    pub bones: u32,
    pub morphs: u32,
    pub times: Vec<i32>,
    #[serde(skip)]
    pub(crate) material_bytes: std::ops::Range<usize>,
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
    #[serde(skip)]
    pub(crate) map_bytes: [std::ops::Range<usize>; 5],
    pub flags: u32,
    pub specular: [f32; 4],
}

// 首帧所有有效位置点都参与计算，包括未被三角面引用的点。对外使用磁盘 XYZ。
// 含非有限坐标的网格仍可索引，读取几何时才报错。
#[derive(Serialize, Debug)]
pub struct Bounds {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub size: [f32; 3],
    pub center: [f32; 3],
}

fn bounds(bytes: &[u8]) -> Result<Option<Bounds>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for point in bytes.chunks_exact(12) {
        for (axis, value) in point.chunks_exact(4).enumerate() {
            let n = f32::from_le_bytes(value.try_into()?);
            if !n.is_finite() {
                continue;
            }
            min[axis] = min[axis].min(n);
            max[axis] = max[axis].max(n);
        }
    }
    let size: [f32; 3] = std::array::from_fn(|i| max[i] - min[i]);
    if !size.iter().all(|x| x.is_finite()) {
        return Ok(None);
    }
    let center = std::array::from_fn(|i| min[i] + size[i] * 0.5);
    Ok(Some(Bounds {
        min,
        max,
        size,
        center,
    }))
}

#[derive(Default, Debug)]
pub struct Bank {
    pub shaders: Vec<Shader>,
    pub meshes: Vec<Mesh>,
    pub materials: Vec<Material>,
    pub textures: Vec<(String, u32)>,
    pub skeletons: Vec<Skeleton>,
    pub animations: Vec<Animation>,
}

#[derive(Debug)]
pub struct Shader {
    pub name: String,
    pub fallbacks: Vec<String>,
    pub hash: String,
}

#[derive(Default, Serialize)]
pub struct Geometry {
    pub positions: Vec<f32>,
    pub normals: Vec<f32>,
    pub uv: Vec<f32>,
    pub colors: Vec<u8>,
    pub tangents: Vec<f32>,
    pub joints: Vec<u16>,
    pub weights: Vec<f32>,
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
        let start = size - self.0.len();
        let material = self.text()?;
        let offset = size - self.0.len();
        let points = self.int()?;
        let bounds = bounds(self.take((points as usize).checked_mul(12).context("位置表过长")?)?)?;
        let (bones, times) = self.index_frames()?;
        let vertices = self.table(stride)?;
        let triangles = self.table(12)?;
        Ok(Mesh {
            name,
            material,
            material_bytes: start..offset,
            points,
            bounds,
            vertices,
            triangles,
            bones,
            morphs: times.len() as u32,
            times,
            offset,
            length: size - self.0.len() - offset,
            stride,
        })
    }
    fn index_frames(&mut self) -> Result<(u32, Vec<i32>)> {
        let bones = self.int()?;
        for _ in 0..bones {
            self.take(4)?;
            self.table(8)?;
        }
        let mut times = Vec::new();
        for _ in 0..self.int()? {
            times.push(self.int()? as i32);
            self.table(12)?;
            self.table(12)?;
        }
        Ok((bones, times))
    }
    fn skip_record(&mut self, kind: &str) -> Result<()> {
        match kind {
            "body" => self.body(0)?,
            _ => bail!("未知 BRF 区段 {kind}"),
        }
        Ok(())
    }
}

pub fn parse(bytes: &[u8]) -> Result<Bank> {
    read_bank(bytes, None)
}
fn read_bank(bytes: &[u8], mut layout: Option<&mut Archive>) -> Result<Bank> {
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
            if let Some(a) = layout.as_mut() {
                ensure!(
                    a.sections.is_empty() && !warband,
                    "不能修改混合版本的资源包"
                );
                a.warband = true;
            }
            warband = true;
            continue;
        }
        let count = r.int()?;
        if let Some(a) = layout.as_mut() {
            a.section(kind);
        }
        for _ in 0..count {
            let start = bytes.len() - r.0.len();
            let name = r.text()?;
            let payload = bytes.len() - r.0.len();
            let label = layout.as_ref().map(|_| name.clone());
            match kind {
                "shader" => {
                    r.take(8)?;
                    r.text()?;
                    let mut fallbacks = vec![];
                    for _ in 0..r.int()? {
                        fallbacks.push(r.text()?);
                    }
                    r.table(16)?;
                    bank.shaders.push(Shader {
                        name,
                        fallbacks,
                        hash: crate::edit::digest(&bytes[payload..bytes.len() - r.0.len()]),
                    });
                }
                "skeleton" => bank.skeletons.push(r.skeleton(name)?),
                "skeleton_anim" => bank.animations.push(r.animation(name, bytes.len())?),
                "mesh" => bank.meshes.push(r.mesh(name, warband, bytes.len())?),
                "texture" => {
                    bank.textures.push((name, r.int()?));
                }
                "material" => {
                    let flags = r.int()?;
                    let shader = r.text()?;
                    let mut maps: [String; 5] = Default::default();
                    let mut map_bytes = std::array::from_fn(|_| 0..0);
                    for (map, range) in maps.iter_mut().zip(&mut map_bytes) {
                        let start = bytes.len() - r.0.len();
                        *map = r.text()?;
                        *range = start..bytes.len() - r.0.len();
                    }
                    let mut specular = [0.0; 4];
                    for value in &mut specular {
                        *value = f32::from_bits(r.int()?);
                    }
                    bank.materials.push(Material {
                        name,
                        shader,
                        maps,
                        map_bytes,
                        flags,
                        specular,
                    });
                }
                _ => r.skip_record(kind)?,
            }
            if let (Some(a), Some(label)) = (layout.as_mut(), label) {
                a.push(
                    label,
                    &bytes[start..payload],
                    &bytes[payload..bytes.len() - r.0.len()],
                );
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

fn read_record(path: &Path, offset: usize, length: usize) -> Result<Vec<u8>> {
    let mut file = std::fs::File::open(path)?;
    file.seek(SeekFrom::Start(offset as u64))?;
    let mut bytes = vec![0; length];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}
// 整包已在内存时直接取记录，避免逐个网格重新打开文件。
fn slice(archive: &[u8], offset: usize, length: usize) -> Result<&[u8]> {
    archive
        .get(offset..offset + length)
        .context("资源包已截断，请重新载入")
}
impl Mesh {
    pub(crate) fn geometry_in(&self, archive: &[u8], frame: u32) -> Result<Geometry> {
        self.decode(slice(archive, self.offset, self.length)?, frame)
    }
    pub(crate) fn geometry(&self, path: &Path, frame: u32) -> Result<Geometry> {
        let bytes = read_record(path, self.offset, self.length)?;
        self.decode(&bytes, frame)
    }
    fn decode(&self, bytes: &[u8], frame: u32) -> Result<Geometry> {
        let mut r = Reader(bytes);
        let n = r.int()? as usize;
        ensure!(n == self.points as usize, "位置表已改变，请重新载入");
        let points = r.take(n.checked_mul(12).context("位置表过长")?)?;
        let weights = r.weights(n)?;
        let morph = r.morph(frame)?;
        let mut normals = &[][..];
        let mut positions = points;
        if let Some((p, n)) = morph {
            ensure!(
                p.len() == points.len() && (n.is_empty() || n.len() / 12 == self.vertices as usize),
                "形变帧与网格不匹配"
            );
            positions = p;
            normals = n;
        }
        ensure!(r.int()? == self.vertices, "网格已改变，请重新载入");
        let mut geo = Geometry::default();
        for vertex in 0..self.vertices as usize {
            let idx = r.int()? as usize;
            ensure!(idx < n, "位置索引越界");
            floats(&positions[idx * 12..idx * 12 + 12], &mut geo.positions)?;
            if let Some(w) = weights.get(idx) {
                geo.joints.extend(w.ids);
                geo.weights.extend(w.weights);
            }
            let color = r.take(4)?;
            geo.colors.extend([color[2], color[1], color[0]]);
            let normal = r.take(12)?;
            let normal = normals.get(vertex * 12..vertex * 12 + 12).unwrap_or(normal);
            floats(normal, &mut geo.normals)?;
            if self.stride == 41 {
                floats(r.take(12)?, &mut geo.tangents)?;
                // BRF 轴交换会反转叉积的方向。
                geo.tangents
                    .push(if r.take(1)?[0] == 0 { 1.0 } else { -1.0 });
            }
            floats(r.take(8)?, &mut geo.uv)?;
            let v = geo.uv.last_mut().unwrap();
            *v = 1.0 - *v;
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
        assert_eq!(bank.textures, [("a.dds".to_owned(), 0)]);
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
            material_bytes: 0..0,
            points: 1,
            bounds: None,
            vertices: 2,
            triangles: 1,
            bones: 0,
            morphs: 0,
            times: vec![],
            offset: 0,
            length: data.len(),
            stride: 28,
        };
        let g = mesh.decode(&data, 0).unwrap();
        assert_eq!(g.positions, [1., 0., 0., 1., 0., 0.]);
        assert_eq!(g.uv, [0., 1., 1., 1.]);
        assert_eq!(g.indices, [0, 1, 0]);
        let last = data.len() - 4;
        data[last] = 2;
        assert!(mesh.decode(&data, 0).is_err());
    }

    #[test]
    fn bounds_keep_file_axes_and_offset() {
        let data: Vec<u8> = [2.0f32, -4., 7., 6., 2., -1.]
            .into_iter()
            .flat_map(f32::to_le_bytes)
            .collect();
        let b = bounds(&data).unwrap().unwrap();
        assert_eq!(b.center, [4., -1., 3.]);
        assert_eq!(b.size, [4., 6., 8.]);
        assert!(bounds(&[]).unwrap().is_none());
    }
}
