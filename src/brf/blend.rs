/*
 * [INPUT]: BRF 网格、指定的形变帧序号与权重
 * [OUTPUT]: 叠加基础帧差异后的临时几何
 * [POS]: 兵种面部形变与原始 BRF 之间的只读边界
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Geometry, Mesh, read_record};
use anyhow::{Result, ensure};
use std::path::Path;

fn accumulate(out: &mut [f32], rest: &[f32], sample: &[f32], scale: f32) -> Result<()> {
    ensure!(
        out.len() == sample.len() && sample.len() == rest.len(),
        "形变数据长度不一致"
    );
    for ((v, base), target) in out.iter_mut().zip(rest).zip(sample) {
        *v += scale * (target - base);
        ensure!(v.is_finite(), "形变结果超出范围");
    }
    Ok(())
}

impl Mesh {
    pub(crate) fn blend(&self, path: &Path, keys: &[(u32, f32)]) -> Result<Geometry> {
        ensure!(
            keys.len() <= 63 && self.vertices <= 65536 && self.length <= 64 * 1024 * 1024,
            "超出面部预览上限"
        );
        let bytes = read_record(path, self.offset, self.length)?;
        let mut result = self.decode(&bytes, 0)?;
        let base = result.positions.clone();
        let normals = result.normals.clone();
        for &(frame, weight) in keys {
            ensure!(weight.is_finite(), "形变权重无效");
            let target = self.decode(&bytes, frame)?;
            accumulate(&mut result.positions, &base, &target.positions, weight)?;
            accumulate(&mut result.normals, &normals, &target.normals, weight)?;
        }
        for n in result.normals.as_chunks_mut::<3>().0 {
            let len = n[0].hypot(n[1]).hypot(n[2]);
            if len > 0. {
                for x in n {
                    *x /= len;
                }
            }
        }
        Ok(result)
    }
}

#[test]
fn all_targets_are_relative_to_the_same_base() {
    let mut out = [1., 3.];
    accumulate(&mut out, &[1., 3.], &[3., 4.], 0.5).unwrap();
    accumulate(&mut out, &[1., 3.], &[4., 2.], -0.5).unwrap();
    assert_eq!(out, [0.5, 4.]);
}
