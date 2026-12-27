/*
 * [INPUT]: 逐面的顶点、法线、纹理坐标和骨骼权重
 * [OUTPUT]: 合并重复数据后的 BRF 网格记录
 * [POS]: OBJ 和 SMD 导入共用的网格编码
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use crate::{brf::encoded, smd::Corner};
use anyhow::{Result, ensure};
use std::collections::{BTreeMap, HashMap};

/// 一个顶点在某种形变下的位置和法线。
type Moved = ([f32; 3], [f32; 3]);

#[derive(Default)]
pub(super) struct Shape {
    points: Vec<(Corner, Vec<Moved>)>,
    vertices: Vec<(u32, Corner, Vec<Moved>)>,
    faces: Vec<[u32; 3]>,
    known: HashMap<Vec<u32>, u32>,
    seen: HashMap<Vec<u32>, u32>,
}

impl Shape {
    /// 权重按位置保存，所以位置相同而权重不同时要分开。形变帧也按位置保存。
    fn vertex(&mut self, corner: Corner, moved: Vec<Moved>) -> u32 {
        let bits = |v: &[f32]| v.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
        let mut key = bits(&corner.position);
        for (bone, weight) in &corner.weights {
            key.extend([*bone as u32, weight.to_bits()]);
        }
        for (position, _) in &moved {
            key.extend(bits(position));
        }
        let point = *self.known.entry(key).or_insert_with(|| {
            self.points.push((corner.clone(), moved.clone()));
            self.points.len() as u32 - 1
        });
        let mut key = vec![point];
        key.extend(bits(&corner.normal));
        key.extend(bits(&corner.uv));
        for (_, normal) in &moved {
            key.extend(bits(normal));
        }
        *self.seen.entry(key).or_insert_with(|| {
            self.vertices.push((point, corner, moved));
            self.vertices.len() as u32 - 1
        })
    }

    pub fn triangle(&mut self, corners: [Corner; 3]) {
        self.deformed(corners, [vec![], vec![], vec![]]);
    }

    /// 带形变帧的三角面。每个角的形变数必须相同。
    pub fn deformed(&mut self, corners: [Corner; 3], moved: [Vec<Moved>; 3]) {
        let [a, b, c] = corners;
        let [x, y, z] = moved;
        let face = [self.vertex(a, x), self.vertex(b, y), self.vertex(c, z)];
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
        for (i, (point, _)) in self.points.iter().enumerate() {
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
        let shapes = self.points.first().map_or(0, |p| p.1.len());
        put(&[shapes as u32]);
        for shape in 0..shapes {
            // 与原版头部模型相同，第一种形变的时间是 10，之后每种加 10
            put(&[(shape as u32 + 1) * 10, self.points.len() as u32]);
            for (_, moved) in &self.points {
                put(&moved[shape].0.map(f32::to_bits));
            }
            put(&[count as u32]);
            for (_, _, moved) in &self.vertices {
                put(&moved[shape].1.map(f32::to_bits));
            }
        }
        put(&[count as u32]);
        for (point, corner, _) in &self.vertices {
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
