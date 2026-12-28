/*
 * [INPUT]: 换算好的 Machine、材质名和上次导入的记录
 * [OUTPUT]: 每个零件的网格、碰撞盒和场景物件，以及供 Lua 播放的逐帧位置
 * [POS]: 机械导入。零件由游戏内脚本逐帧摆放，没有骨骼数量限制，移动和缩放都保留
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{model::quoted, shape::Shape, *};
use crate::{
    brf::encoded,
    import::{Course, Machine, Place},
    warband::rows::Rows,
};
use std::fmt::Write;

/// 可移动，人和马碰得到移动过的零件。
const MOVEABLE: u32 = 0x10000;

impl Work<'_> {
    /// 写入零件，返回写进 scene_props.txt 的原文。
    pub(super) fn machine(
        &mut self,
        name: &str,
        machine: &Machine,
        paints: &[Option<String>],
        previous: Option<&str>,
    ) -> Result<String> {
        let mut rows = String::new();
        for (i, block) in machine.blocks.iter().enumerate() {
            let part = format!("{name}_p{i}");
            let mut low = [f32::INFINITY; 3];
            let mut high = [f32::NEG_INFINITY; 3];
            let mut shapes = vec![];
            for (paint, faces) in &block.faces {
                let material = paints[*paint].as_deref().context("缺少材质")?;
                for chunk in faces.chunks(65535 / 3) {
                    let mut shape = Shape::default();
                    for corners in chunk {
                        for corner in corners {
                            for axis in 0..3 {
                                low[axis] = low[axis].min(corner.position[axis]);
                                high[axis] = high[axis].max(corner.position[axis]);
                            }
                        }
                        shape.triangle(corners.clone());
                    }
                    shapes.push(shape.encode(material, self.out.warband)?);
                }
            }
            let single = shapes.len() == 1;
            for (n, bytes) in shapes.into_iter().enumerate() {
                let label = if single {
                    part.clone()
                } else {
                    format!("{part}.{}", n + 1)
                };
                let mut meshes = self.dst.meshes.iter();
                ensure!(
                    !meshes.any(|m| m.record.name.eq_ignore_ascii_case(&label))
                        || self.previous.has("mesh", &label),
                    "模型重名 {label}"
                );
                self.out.insert("mesh", Record::new(&label, bytes));
                self.map("mesh", &block.name, &label, "insert");
            }
            let body = format!("bo_{part}");
            self.out
                .insert("body", Record::new(&body, cuboid(low, high)));
            self.map("body", &block.name, &body, "insert");
            writeln!(rows, "spr_{part} {MOVEABLE} 0 {part} {body} 0\n\n")?;
        }
        let path = self.dst.root.join("scene_props.txt");
        let bytes = fs::read(path).context("目标没有 scene_props.txt")?;
        let mut table = Rows::parse(&bytes, 1)?;
        match previous {
            // 零件数量变了会改变后面物件的编号，只在原位替换
            Some(old) => {
                ensure!(
                    old.matches("spr_").count() == machine.blocks.len(),
                    "零件数量和上次不同，场景物件的编号会错位，请换一个名称导入"
                );
                table.replace(old, &rows)?;
            }
            None => {
                let known = String::from_utf8_lossy(&bytes);
                let mark = format!("spr_{name}_p0 ");
                ensure!(!known.contains(&mark), "场景物件重名 {mark}");
                table.extend(&rows, machine.blocks.len());
            }
        }
        self.job.add(
            false,
            "scene_props.txt".into(),
            Some(&digest(&bytes)),
            Some(table.bytes()),
        )?;
        self.map("prop", "", &format!("spr_{name}_p0"), "insert");
        self.plan.warnings.insert(
            "新场景物件加在表尾。由模块系统编译的 MOD 请同步修改 module_scene_props.py，否则下次编译会覆盖"
                .into(),
        );
        Ok(rows)
    }
}

/// 包住零件的长方体，薄片也留出 1 厘米厚。
fn cuboid(low: [f32; 3], high: [f32; 3]) -> Vec<u8> {
    let (mut a, mut b) = (low, high);
    for axis in 0..3 {
        if b[axis] - a[axis] < 0.01 {
            let middle = (a[axis] + b[axis]) / 2.;
            (a[axis], b[axis]) = (middle - 0.005, middle + 0.005);
        }
    }
    let mut out = encoded("manifold");
    let mut put = |v: u32| out.extend(v.to_le_bytes());
    put(8);
    for i in 0..8 {
        for axis in 0..3 {
            put((if i >> axis & 1 == 0 { a } else { b })[axis].to_bits());
        }
    }
    // 从外面看逆时针，与原版的碰撞体相同
    const SIDES: [[u32; 4]; 6] = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [1, 3, 7, 5],
        [3, 2, 6, 7],
        [2, 0, 4, 6],
    ];
    put(6);
    for side in SIDES {
        put(u32::MAX);
        put(0);
        put(4);
        side.into_iter().for_each(&mut put);
    }
    out
}

/// 一段动画压成整数：位置 0.1 毫米，四元数万分之一，缩放千分之一。
fn course(out: &mut String, course: &Course) -> Result<()> {
    let places = || course.frames.iter().flatten();
    let scaled = places().any(|p| (p.size - glam::DVec3::ONE).abs().max_element() > 0.002);
    write!(
        out,
        "\t\t[\"{}\"] = {{ seconds = {:.4}, frames = {}, cyclic = {}, scaled = {scaled}, data = \"",
        quoted(&course.name),
        course.seconds,
        course.frames.len(),
        course.looped
    )?;
    for (i, Place { at, turn, size }) in places().enumerate() {
        let gap = if i == 0 { "" } else { " " };
        let [x, y, z] = (*at * 10_000.).round().as_i64vec3().to_array();
        let [a, b, c, d] = turn.to_array().map(|v| (v * 10_000.).round() as i64);
        write!(out, "{gap}{x} {y} {z} {a} {b} {c} {d}")?;
        if scaled {
            let [x, y, z] = (*size * 1000.).round().as_i64vec3().to_array();
            write!(out, " {x} {y} {z}")?;
        }
    }
    out.push_str("\" },\n");
    Ok(())
}

/// 供游戏内脚本播放的说明。
pub(super) fn card(name: &str, machine: &Machine) -> Result<String> {
    let mut out = format!("return {{\n\tformat = 1,\n\tname = \"{name}\",\n\tparts = {{\n");
    for (i, block) in machine.blocks.iter().enumerate() {
        let [x, y, z] = block.rest.at.to_array();
        let [a, b, c, d] = block.rest.turn.to_array();
        writeln!(
            out,
            "\t\t{{ prop = \"spr_{name}_p{i}\", name = \"{}\", at = {{ {x:.4}, {y:.4}, {z:.4} }}, turn = {{ {a:.5}, {b:.5}, {c:.5}, {d:.5} }} }},",
            quoted(&block.name)
        )?;
    }
    out.push_str("\t},\n\tclips = {\n");
    for item in &machine.courses {
        course(&mut out, item)?;
    }
    out.push_str("\t},\n}\n");
    Ok(out)
}
