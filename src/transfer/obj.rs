/*
 * [INPUT]: 单材质静态 OBJ 与指定材质
 * [OUTPUT]: BRF 三角形网格记录
 * [POS]: 沿用 OpenBRF 的 X 轴和纹理 V 轴转换
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::*;
use crate::brf::encoded;
type V = [f32; 3];

fn index(s: &str, len: usize) -> Result<usize> {
    let n = s.parse::<isize>()?;
    let id = if n < 0 {
        len.checked_add_signed(n)
    } else {
        (n as usize).checked_sub(1)
    };
    id.filter(|&i| i < len).context("OBJ 索引越界")
}
fn vector<const N: usize>(words: &[&str]) -> Result<[f32; N]> {
    let mut out = [0.; N];
    for (i, v) in out.iter_mut().enumerate() {
        *v = words.get(i).context("OBJ 缺少坐标")?.parse::<f32>()?;
        ensure!(v.is_finite(), "无效坐标");
    }
    Ok(out)
}
fn normal(a: V, b: V, c: V) -> Result<V> {
    let sub = |p: V| -> V { std::array::from_fn(|i| p[i] - a[i]) };
    let (u, v) = (sub(c), sub(b));
    let n: V = std::array::from_fn(|i| {
        let j = (i + 1) % 3;
        let k = (i + 2) % 3;
        u[j] * v[k] - u[k] * v[j]
    });
    let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
    ensure!(len.is_finite() && len > 0., "OBJ 有退化三角面");
    Ok(n.map(|v| v / len))
}
fn mesh(text: &str, material: &str, wb: bool) -> Result<Vec<u8>> {
    let mut xyz = Vec::<V>::new();
    let mut uv = vec![];
    let mut normals = vec![];
    let mut verts = vec![];
    for line in text.lines() {
        let cols = line
            .split('#')
            .next()
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>();
        let Some((&op, args)) = cols.split_first() else {
            continue;
        };
        match op {
            "v" | "vn" => {
                let [x, y, z] = vector(args)?;
                if op == "v" { &mut xyz } else { &mut normals }.push([-x, y, z]);
            }
            "vt" => {
                let [u, v] = vector(args)?;
                uv.push([u, 1. - v]);
            }
            "f" => {
                ensure!((3..=4).contains(&args.len()), "请先把多边形三角化");
                let mut face = vec![];
                for corner in args {
                    let mut fields = corner.split('/');
                    let point = index(fields.next().unwrap(), xyz.len())?;
                    let tex = fields
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| index(s, uv.len()))
                        .transpose()?
                        .map_or([0.; 2], |i| uv[i]);
                    let norm = fields
                        .next()
                        .filter(|s| !s.is_empty())
                        .map(|s| index(s, normals.len()))
                        .transpose()?
                        .map(|i| normals[i]);
                    face.push((point, tex, norm));
                }
                for i in 2..face.len() {
                    let tri = [face[0], face[i - 1], face[i]];
                    let [a, b, c] = tri.map(|p| xyz[p.0]);
                    let n = normal(a, b, c)?;
                    for (p, t, v) in tri {
                        verts.push((p, t, v.unwrap_or(n)));
                    }
                }
            }
            _ => {}
        }
    }
    ensure!(
        !verts.is_empty() && verts.len() <= 65535,
        "OBJ 需要 1 到 21845 个三角面"
    );
    let mut out = vec![0; 4];
    out.extend(encoded(material));
    out.extend(u32::try_from(xyz.len())?.to_le_bytes());
    out.extend(xyz.into_iter().flatten().flat_map(f32::to_le_bytes));
    out.extend([0; 8]);
    let count = verts.len() as u32;
    out.extend(count.to_le_bytes());
    for (p, t, n) in verts {
        out.extend((p as u32).to_le_bytes());
        out.extend([255; 4]);
        out.extend(n.into_iter().chain(t).flat_map(f32::to_le_bytes));
        if !wb {
            out.extend(t.into_iter().flat_map(f32::to_le_bytes));
        }
    }
    out.extend((count / 3).to_le_bytes());
    out.extend((0..count).flat_map(u32::to_le_bytes));
    Ok(out)
}
impl Work<'_> {
    pub fn obj(&mut self) -> Result<()> {
        let file = self.req.file.as_ref().context("请提供 OBJ 文件")?;
        ensure!(
            file.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("obj")),
            "仅支持静态 OBJ"
        );
        let name = self.req.name.as_deref().context("需要模型名称")?;
        valid(name)?;
        ensure!(
            !self
                .dst
                .meshes
                .iter()
                .any(|m| m.record.name.eq_ignore_ascii_case(name)),
            "模型重名"
        );
        let mat = self.req.material.as_deref().context("请选择已有材质")?;
        ensure!(
            self.dst.materials.contains_key(&mat.to_ascii_lowercase()),
            "未找到材质"
        );
        let bytes = mesh(&fs::read_to_string(file)?, mat, self.out.warband)?;
        self.out.insert("mesh", Record::new(name, bytes));
        self.map("mesh", "", name, "insert");
        Ok(())
    }
}
