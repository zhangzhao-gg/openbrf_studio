/*
 * [INPUT]: 逐面的顶点、法线、纹理坐标和骨骼权重
 * [OUTPUT]: 合并重复数据后的 BRF 网格记录
 * [POS]: OBJ 和 SMD 导入共用的网格编码
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{brf::encoded, smd::Corner};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
pub(super) struct Shape {
    points: Vec<Corner>,
    vertices: Vec<(u32, Corner)>,
    faces: Vec<[u32; 3]>,
    known: HashMap<Vec<u32>, u32>,
    seen: HashMap<Vec<u32>, u32>,
}

impl Shape {
    /// 权重按位置保存，所以位置相同而权重不同时要分开。
    fn vertex(&mut self, corner: Corner) -> u32 {
        let bits = |v: &[f32]| v.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
        let mut key = bits(&corner.position);
        for (bone, weight) in &corner.weights {
            key.extend([*bone as u32, weight.to_bits()]);
        }
        let point = *self.known.entry(key).or_insert_with(|| {
            self.points.push(corner.clone());
            self.points.len() as u32 - 1
        });
        let mut key = vec![point];
        key.extend(bits(&corner.normal));
        key.extend(bits(&corner.uv));
        *self.seen.entry(key).or_insert_with(|| {
            self.vertices.push((point, corner));
            self.vertices.len() as u32 - 1
        })
    }

    pub fn triangle(&mut self, corners: [Corner; 3]) {
        let face = corners.map(|c| self.vertex(c));
        self.faces.push(face);
    }

    pub fn encode(self, material: &str, warband: bool) -> Result<Vec<u8>> {
        let count = self.vertices.len();
        ensure!(count > 0, "模型没有三角面");
        ensure!(
            count <= 65535,
            "模型有 {count} 个顶点，上限是 65535，请先拆分"
        );
        // 引擎靠这个标志识别战团的顶点格式，缺少时按骑砍 1 读取，启动就报顶点编号无效
        let flags: u32 = if warband { 0x20000 } else { 0 };
        let mut out = flags.to_le_bytes().to_vec();
        out.extend(encoded(material));
        let mut put = |values: &[u32]| out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
        put(&[self.points.len() as u32]);
        let mut groups: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (i, point) in self.points.iter().enumerate() {
            put(&point.position.map(f32::to_bits));
            for (bone, weight) in &point.weights {
                let group = groups.entry(*bone).or_default();
                group.extend([i as u32, weight.to_bits()]);
            }
        }
        put(&[groups.len() as u32]);
        for (bone, links) in groups {
            put(&[bone as u32, links.len() as u32 / 2]);
            put(&links);
        }
        // 没有形变帧
        put(&[0, count as u32]);
        for (point, corner) in &self.vertices {
            let uv = [corner.uv[0], 1. - corner.uv[1]].map(f32::to_bits);
            put(&[*point, u32::MAX]);
            put(&corner.normal.map(f32::to_bits));
            put(&uv);
            if !warband {
                put(&uv);
            }
        }
        put(&[self.faces.len() as u32]);
        put(self.faces.as_flattened());
        Ok(out)
    }
}
