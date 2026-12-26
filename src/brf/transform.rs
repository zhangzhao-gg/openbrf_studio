/*
 * [INPUT]: 已校验网格的二进制布局与文件坐标中的变换
 * [OUTPUT]: 仅更新位置、法线和切线的网格字节，以及写入前的预览几何
 * [POS]: BRF 几何编辑的格式边界
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
#[cfg(feature = "render")]
use super::read_record;
use super::{Geometry, Mesh, Reader};
use anyhow::{Result, ensure};
#[cfg(feature = "render")]
use std::path::Path;

struct Transform {
    scale: f32,
    offset: [f32; 3],
    axes: [(f32, f32); 3],
}

impl Transform {
    fn new(scale: f32, offset: [f32; 3], rotate: [f32; 3]) -> Result<Self> {
        ensure!(scale.is_finite() && scale > 0., "缩放必须为有限正数");
        ensure!(
            offset.iter().chain(&rotate).all(|x| x.is_finite()),
            "位移和角度必须为有限值"
        );
        Ok(Self {
            scale,
            offset,
            axes: rotate.map(|a| (a % 360.).to_radians().sin_cos()),
        })
    }

    // 在文件原点等比缩放，依次绕 X、Y、Z 正向旋转，最后平移。
    fn vector(&self, bytes: &mut [u8], position: bool) -> Result<()> {
        let mut v = [0f32; 3];
        for (x, raw) in v.iter_mut().zip(bytes.as_chunks::<4>().0) {
            *x = f32::from_le_bytes(*raw);
            if position {
                *x *= self.scale;
            }
        }
        for ((a, b), (sin, cos)) in [(1, 2), (2, 0), (0, 1)].into_iter().zip(self.axes) {
            if sin == 0. && cos == 1. {
                continue;
            }
            (v[a], v[b]) = (v[a] * cos - v[b] * sin, v[a] * sin + v[b] * cos);
        }
        for (i, raw) in bytes.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let mut x = v[i];
            if position && self.offset[i] != 0. {
                x += self.offset[i];
            }
            ensure!(x.is_finite(), "变换会产生非有限坐标");
            raw.copy_from_slice(&x.to_le_bytes());
        }
        Ok(())
    }

    fn table(&self, r: &mut Reader<'_>, dst: &mut [u8], position: bool) -> Result<()> {
        let start = dst.len() - r.0.len() + 4;
        r.table(12)?;
        let end = dst.len() - r.0.len();
        for v in dst[start..end].as_chunks_mut::<12>().0 {
            self.vector(v, position)?;
        }
        Ok(())
    }
}

impl Mesh {
    pub(crate) fn transform(
        &self,
        file: &mut [u8],
        scale: f32,
        offset: [f32; 3],
        rotate: [f32; 3],
    ) -> Result<()> {
        let change = Transform::new(scale, offset, rotate)?;
        self.moved(&mut file[self.offset..self.offset + self.length], &change)?;
        Ok(())
    }

    /// 变换后的基础帧，与写入时使用同一段代码，不改动文件。
    #[cfg(feature = "render")]
    pub(crate) fn transformed(
        &self,
        path: &Path,
        scale: f32,
        offset: [f32; 3],
        rotate: [f32; 3],
    ) -> Result<Geometry> {
        let mut data = read_record(path, self.offset, self.length)?;
        self.moved(&mut data, &Transform::new(scale, offset, rotate)?)
    }

    fn moved(&self, data: &mut [u8], change: &Transform) -> Result<Geometry> {
        let src = data.to_vec();
        let mut r = Reader(&src);
        change.table(&mut r, data, true)?;
        for _ in 0..r.int()? {
            r.take(4)?;
            r.table(8)?;
        }
        for _ in 0..r.int()? {
            r.take(4)?;
            change.table(&mut r, data, true)?;
            change.table(&mut r, data, false)?;
        }
        let count = r.int()?;
        ensure!(count == self.vertices, "顶点数不一致");
        for _ in 0..count {
            let start = data.len() - r.0.len();
            r.take(self.stride)?;
            change.vector(&mut data[start + 8..start + 20], false)?;
            if self.stride == 41 {
                change.vector(&mut data[start + 20..start + 32], false)?;
            }
        }
        self.decode(data, 0)
    }
}
