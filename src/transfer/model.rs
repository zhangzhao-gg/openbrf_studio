/*
 * [INPUT]: GLB、glTF、FBX 或 SMD，动作区间、事件和受击范围
 * [OUTPUT]: 新骨架、蒙皮网格、材质贴图、动画、动作表、受击范围和供 Lua 读取的说明
 * [POS]: 外来生物和机械的一次性导入，全部文件在同一次确认里写入
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{shape::Shape, *};
use crate::{
    Clip, Skeleton,
    brf::encoded,
    import::{Model, Motion, Options, PALETTE, Scene},
    key,
    smd::Corner,
    warband::{ActionBlock, ActionTable, Capsule, bodies, rows},
};
use glam::Vec3;
use std::fmt::Write;

/// 受击范围文件，模组没有时从本体复制一份再加。
const BODIES: &str = "Data/skeleton_bodies.xml";

/// 动画里的一个时刻，用帧号表示。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub name: String,
    pub frame: i32,
}

/// 动作表里的一个动作，取某段动画的一个区间。
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Act {
    pub name: String,
    /// 文件里的动画名。
    pub clip: String,
    pub start: Option<i32>,
    /// 不写时取动画的最后一帧。
    pub end: Option<i32>,
    /// 播放一遍的时长，不写时按原速。
    pub seconds: Option<f64>,
    /// 循环播放，不写时看首尾姿势是否相同。
    pub cyclic: Option<bool>,
    /// 从上一个动作过渡的帧数，0 到 254。
    pub blend: Option<u8>,
    /// 动作头的 acf 标志，见模块系统 header_animations.py。
    pub flags: u32,
    /// 动作头的 amf 标志，低位是优先级。不写时可被移动打断。
    pub master: Option<u32>,
    /// 其余 arf 标志，与过渡和循环合并。
    pub sequence: u32,
    /// 最多两个声音点，0 到 1。配合 arf_make_walk_sound 等标志使用。
    pub sounds: Vec<f64>,
    /// 供 Lua 触发的事件。
    pub events: Vec<Event>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Import {
    pub options: Options,
    /// 不写时每段动画各成一个动作。
    pub actions: Option<Vec<Act>>,
    /// 手工调整过的受击范围，键是骨骼名，值为 null 表示这根骨骼不受击。
    pub bodies: BTreeMap<String, Option<Capsule>>,
    /// 登记成种族，写入 skins.txt。
    pub race: bool,
    /// 登记成坐骑，写入 item_kinds1.txt。值是被复制属性的现有坐骑，例如 itm_saddle_horse。
    pub mount: Option<String>,
}

/// 资源名只用小写字母、数字和下划线。
fn slug(text: &str) -> String {
    let plain = text.trim().rsplit(['|', ':']).next().unwrap_or(text);
    let mut out = String::new();
    for c in plain.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_owned()
}

/// 与模块系统的 pack2f 相同，0 表示没有声音点。
fn pack(sounds: &[f64]) -> Result<u32> {
    ensure!(sounds.len() <= 2, "动作最多有两个声音点，更多请用事件");
    let mut out = 0;
    for (i, &at) in sounds.iter().enumerate() {
        ensure!((0. ..=1.).contains(&at), "声音点需要在 0 到 1 之间");
        out |= ((at * 255.) as u32).max(1) << (8 * i);
    }
    Ok(out)
}

struct Row {
    name: String,
    clip: String,
    start: i32,
    end: i32,
    seconds: f64,
    cyclic: bool,
    events: Vec<Event>,
    block: ActionBlock,
}

fn row(act: &Act, name: String, clip: String, motion: &Motion, fps: f64) -> Result<Row> {
    let last = i32::try_from(motion.frames.len())? - 1;
    let start = act.start.unwrap_or(0);
    let end = act.end.unwrap_or(last);
    ensure!(
        (0..=last).contains(&start) && (0..=last).contains(&end),
        "动作 {name} 的帧区间 {start}～{end} 超出 0～{last}"
    );
    let span = f64::from((end - start).abs());
    let seconds = act.seconds.unwrap_or((span / fps).max(1. / fps));
    ensure!(
        seconds.is_finite() && seconds > 0.,
        "动作 {name} 的时长需要大于 0"
    );
    let whole = (start, end) == (0, last);
    let cyclic = act.cyclic.unwrap_or(whole && motion.looped);
    let blend = u32::from(act.blend.unwrap_or(3));
    ensure!(blend < 255, "过渡最多 254 帧");
    const CYCLIC: u32 = 0x1000_0000;
    let sequence = act.sequence & !0xff | (blend + 1) | if cyclic { CYCLIC } else { 0 };
    // amf_play、amf_keep 与中等优先级，单次动作播完停在最后一帧
    let master = act
        .master
        .unwrap_or(if cyclic { 0x0200_0050 } else { 0x0600_0050 });
    let sounds = pack(&act.sounds)?;
    for event in &act.events {
        ensure!(
            (start.min(end)..=start.max(end)).contains(&event.frame),
            "动作 {name} 的事件 {} 不在帧区间里",
            event.name
        );
        ensure!(
            !event.name.is_empty()
                && event
                    .name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "事件名只用英文、数字和下划线：{}",
            event.name
        );
    }
    let block = ActionBlock {
        name: name.clone(),
        lines: vec![
            format!(" {name} {} {master}  1", act.flags),
            format!(
                "  {seconds:.6} {clip} {start} {end} {sequence} {sounds} 0.000000 0.000000 0.000000  0.000000 "
            ),
        ],
    };
    Ok(Row {
        name,
        clip,
        start,
        end,
        seconds,
        cyclic,
        events: act.events.clone(),
        block,
    })
}

fn clip(motion: &Motion) -> Result<Clip> {
    let bones = motion.frames.first().map_or(0, |f| f.1.len());
    let time = |i: usize| i32::try_from(i);
    let mut rotations = vec![];
    for bone in 0..bones {
        let track = motion.frames.iter().enumerate();
        let track = track.map(|(i, f)| Ok((time(i)?, f.1[bone].as_quat().to_array())));
        rotations.push(track.collect::<Result<_>>()?);
    }
    let path = motion.frames.iter().enumerate();
    let path = path.map(|(i, f)| Ok((time(i)?, f.0.as_vec3().to_array())));
    Ok(Clip {
        rotations,
        translation: path.collect::<Result<_>>()?,
    })
}

impl Work<'_> {
    pub fn import(&mut self) -> Result<()> {
        let file = self.req.file.as_ref().context("请提供模型文件")?;
        let name = self.req.name.as_deref().context("需要资源名称")?;
        ensure!(
            !name.is_empty() && slug(name) == *name,
            "名称只用小写英文、数字和下划线，例如 fox"
        );
        let settings = self.req.import.clone().unwrap_or_default();
        let options = &settings.options;
        let model = Model::new(Scene::open(file, options.fps)?, options)?;
        let skeleton = format!("skel_{name}");
        let taken = |s: &crate::Entry<Skeleton>| s.record.name.eq_ignore_ascii_case(&skeleton);
        ensure!(!self.dst.skeletons.iter().any(taken), "骨架重名 {skeleton}");
        let paints = self.paints(name, &model)?;
        self.meshes(name, &model, &paints)?;
        let bones = Skeleton {
            name: skeleton.clone(),
            bones: model.bones,
        };
        self.out
            .insert("skeleton", Record::new(&skeleton, bones.encode()));
        self.map("skeleton", "", &skeleton, "insert");

        let mut clips = BTreeMap::new();
        for motion in &model.motions {
            let base = format!("{name}_{}", slug(&motion.name));
            let mut label = base.clone();
            let mut n = 2;
            while clips.values().any(|c| *c == label) {
                label = format!("{base}_{n}");
                n += 1;
            }
            let known =
                |a: &crate::Entry<crate::Animation>| a.record.name.eq_ignore_ascii_case(&label);
            ensure!(!self.dst.animations.iter().any(known), "动画重名 {label}");
            let data = clip(motion)?.encode();
            self.out.insert("skeleton_anim", Record::new(&label, data));
            self.map("animation", &motion.name, &label, "insert");
            clips.insert(motion.name.clone(), label);
        }
        let rows = self.rows(name, &settings, &model.motions, &clips)?;
        self.table(&rows)?;

        let mut capsules = {
            let corners = model
                .pieces
                .iter()
                .flat_map(|p| p.triangles.iter().flatten());
            let skin: Vec<_> = corners
                .filter_map(|c| Some((Vec3::from(c.position), c.weights.first()?.0)))
                .collect();
            bodies::fit(&bones.bones, &skin)
        };
        for (bone, capsule) in &settings.bodies {
            let mut all = bones.bones.iter();
            let at = all.position(|b| b.name.eq_ignore_ascii_case(bone));
            capsules[at.with_context(|| format!("骨架没有骨骼 {bone}"))?] = *capsule;
        }
        self.bodies(&skeleton, &bones, &capsules)?;
        let race = settings
            .race
            .then(|| self.race(name, &skeleton, &paints))
            .transpose()?;
        let mount = settings.mount.as_deref();
        let mount = mount.map(|base| self.mount(name, base)).transpose()?;
        let card = card(name, &bones, &rows, &capsules, race, mount.as_deref())?;
        let path = format!("lua/creatures/{name}.lua");
        self.job.add(false, path, None, Some(card.into_bytes()))?;
        self.plan.report = Some(serde_json::to_value(&model.report)?);
        self.advise(&model.report);
        Ok(())
    }

    fn advise(&mut self, report: &crate::import::Report) {
        let mut say = |text: String| self.plan.warnings.insert(text);
        if report.bones > 32 {
            say(format!(
                "骨架有 {} 根骨骼，只能用于 WSE2，原版战团上限是 32 根",
                report.bones
            ));
        }
        if !report.merged.is_empty() {
            say(format!("并入父骨骼：{}", report.merged.join("、")));
        }
        if report.crowded > 0 {
            say(format!(
                "{} 个顶点受 4 根以上骨骼影响，只保留最大的 4 个权重，最多丢掉 {:.0}%",
                report.crowded,
                report.dropped_weight * 100.
            ));
        }
        for clip in &report.clips {
            if clip.usual_cm > 1. {
                say(format!(
                    "{}：骨骼只能转动，皮肤最多偏离原动画 {:.1} 厘米，在 {} 附近",
                    clip.name, clip.error_cm, clip.error_bone
                ));
            }
            if clip.stretch > 1.02 {
                say(format!(
                    "{}：骨骼不能缩放，{} 在原动画里缩放了 {:.0}%",
                    clip.name,
                    clip.stretch_bone,
                    (clip.stretch - 1.) * 100.
                ));
            }
        }
        let height = report.size[2];
        if !(0.2..=30.).contains(&height) {
            say(format!("模型高 {height:.2} 米，请用 height 指定合适的高度"));
        }
    }

    /// 每种材质转出一张贴图和一个材质，返回材质名。
    fn paints(&mut self, name: &str, model: &Model) -> Result<Vec<Option<String>>> {
        let used: BTreeSet<_> = model.pieces.iter().map(|p| p.paint).collect();
        let mut out = vec![None; model.paints.len()];
        for (i, paint) in model.paints.iter().enumerate() {
            if !used.contains(&i) {
                continue;
            }
            if let Some(known) = &self.req.material {
                ensure!(
                    self.dst.materials.contains_key(&known.to_ascii_lowercase()),
                    "未找到材质 {known}"
                );
                out[i] = Some(known.clone());
                continue;
            }
            let base = match slug(&paint.name) {
                s if s.is_empty() => format!("{name}_{i}"),
                s if s.starts_with(name) => s,
                s => format!("{name}_{s}"),
            };
            let mut label = base.clone();
            let mut n = 2;
            while out.iter().flatten().any(|m| *m == label) {
                label = format!("{base}_{n}");
                n += 1;
            }
            let known = self.dst.materials.contains_key(&label);
            ensure!(!known, "目标已有材质 {label}，请换一个名称");
            let taken = self
                .dst
                .textures
                .all()
                .any(|p| key(&crate::filename(p)) == key(&label));
            ensure!(!taken, "目标已有贴图 {label}.dds，请换一个名称");
            let dds = crate::dds::encode(paint.image.as_deref(), paint.color, paint.cutout)
                .with_context(|| format!("材质 {} 的贴图", paint.name))?;
            self.job
                .add(false, format!("Textures/{label}.dds"), None, Some(dds))?;
            let file = format!("{label}.dds");
            self.out.insert("texture", Record::new(&file, vec![0; 4]));
            self.map("texture", &paint.name, &file, "insert");
            // 按 alpha 镂空
            let flags = self
                .req
                .flags
                .unwrap_or(if paint.cutout { 0x3000 } else { 0 });
            let mut data = flags.to_le_bytes().to_vec();
            data.extend(encoded(
                self.req.shader.as_deref().unwrap_or("agent_shader"),
            ));
            data.extend(encoded(&label));
            for _ in 0..4 {
                data.extend(encoded("none"));
            }
            let shine = self.req.specular.unwrap_or([1., 0., 0., 0.]);
            data.extend(shine.into_iter().flat_map(f32::to_le_bytes));
            self.out.insert("material", Record::new(&label, data));
            self.map("material", &paint.name, &label, "insert");
            out[i] = Some(label);
        }
        Ok(out)
    }

    /// 一个 BRF 网格只有一种材质，最多 65535 个顶点。碰到 32 号以后骨骼的三角面另成分件，
    /// 用不蒙皮的着色器，引擎会改由 CPU 计算它们。
    fn meshes(&mut self, name: &str, model: &Model, paints: &[Option<String>]) -> Result<()> {
        const FACES: usize = 65535 / 3;
        let mut parts = vec![];
        for (i, material) in paints.iter().enumerate() {
            let Some(material) = material else { continue };
            let pieces = model.pieces.iter().filter(|p| p.paint == i);
            let far = |face: &&[Corner; 3]| {
                let mut links = face.iter().flat_map(|c| &c.weights);
                links.any(|(bone, _)| *bone >= PALETTE)
            };
            let (slow, fast): (Vec<_>, Vec<_>) = pieces.flat_map(|p| &p.triangles).partition(far);
            for (faces, slow) in [(fast, false), (slow, true)] {
                if faces.is_empty() {
                    continue;
                }
                let material = if slow {
                    self.unskinned(material)?
                } else {
                    material.clone()
                };
                for chunk in faces.chunks(FACES) {
                    let mut shape = Shape::default();
                    for corners in chunk {
                        shape.triangle((*corners).clone());
                    }
                    parts.push((material.clone(), shape));
                }
            }
        }
        ensure!(!parts.is_empty(), "文件里没有三角面");
        let single = parts.len() == 1;
        for (i, (material, shape)) in parts.into_iter().enumerate() {
            let part = if single {
                name.to_owned()
            } else {
                format!("{name}.{}", i + 1)
            };
            let mut meshes = self.dst.meshes.iter();
            ensure!(
                !meshes.any(|m| m.record.name.eq_ignore_ascii_case(&part)),
                "模型重名 {part}"
            );
            let bytes = shape.encode(&material, self.out.warband)?;
            self.out.insert("mesh", Record::new(&part, bytes));
            self.map("mesh", "", &part, "insert");
        }
        Ok(())
    }

    /// 同一张贴图换成不蒙皮的着色器。这个着色器不在 WSE2 的自动替换表里，不会被换回去。
    fn unskinned(&mut self, material: &str) -> Result<String> {
        const SHADER: &str = "standart_shader_bump_nospec_noterraincolor";
        let label = format!("{material}_far");
        let mut record = match self.out.one("material", material) {
            Ok(record) => record.clone(),
            Err(_) => bail!("材质 {material} 不在新资源包里，超过 32 根骨骼的模型需要新建材质"),
        };
        record.rename(&label);
        record.set(0, SHADER)?;
        self.out.insert("material", record);
        self.map("material", material, &label, "insert");
        self.plan.warnings.insert(format!(
            "编号 {PALETTE} 以后的骨骼由 CPU 计算蒙皮，同屏数量多时会变慢"
        ));
        Ok(label)
    }

    fn rows(
        &self,
        name: &str,
        settings: &Import,
        motions: &[Motion],
        clips: &BTreeMap<String, String>,
    ) -> Result<Vec<Row>> {
        let every = || {
            let act = |m: &Motion| Act {
                name: clips[&m.name].clone(),
                clip: m.name.clone(),
                ..Act::default()
            };
            motions.iter().map(act).collect()
        };
        let acts = settings.actions.clone().unwrap_or_else(every);
        let mut out: Vec<Row> = vec![];
        for act in &acts {
            let label = if act.name.starts_with(name) {
                act.name.clone()
            } else {
                format!("{name}_{}", act.name)
            };
            ensure!(
                slug(&label) == label,
                "动作名只用小写英文、数字和下划线：{}",
                act.name
            );
            ensure!(!out.iter().any(|r| r.name == label), "动作重名 {label}");
            let motion = motions.iter().find(|m| m.name == act.clip);
            let motion = motion
                .with_context(|| format!("动作 {label} 引用了没有导入的动画 {}", act.clip))?;
            out.push(row(
                act,
                label,
                clips[&act.clip].clone(),
                motion,
                settings.options.fps,
            )?);
        }
        Ok(out)
    }

    fn table(&mut self, rows: &[Row]) -> Result<()> {
        let path = self.dst.root.join("actions.txt");
        if rows.is_empty() {
            return Ok(());
        }
        if !path.is_file() {
            self.plan
                .warnings
                .insert("目标没有 actions.txt，只写入动画".into());
            return Ok(());
        }
        let bytes = fs::read(path)?;
        let mut table = ActionTable::parse(&bytes)?;
        for row in rows {
            let known = table.blocks.iter().any(|b| b.name == row.name);
            ensure!(!known, "目标已有动作 {}", row.name);
            table.put(ActionBlock {
                name: row.block.name.clone(),
                lines: row.block.lines.clone(),
            })?;
            self.map("action", &row.clip, &row.name, "insert");
        }
        self.job.add(
            false,
            "actions.txt".into(),
            Some(&digest(&bytes)),
            Some(table.bytes()),
        )?;
        self.plan.warnings.insert(
            "新动作加在表尾。由模块系统编译的 MOD 请同步修改 module_animations.py，否则下次编译会覆盖"
                .into(),
        );
        Ok(())
    }

    /// 头、手、小腿都由身体网格代替，各用一个看不见的小三角。返回种族编号。
    fn race(&mut self, name: &str, skeleton: &str, paints: &[Option<String>]) -> Result<usize> {
        let path = self.dst.root.join("skins.txt");
        let bytes = fs::read(path).context("目标没有 skins.txt")?;
        let mut table = rows::Rows::parse(&bytes, 1)?;
        let skins = &self.dst.roster.skins;
        ensure!(skins.len() == table.len(), "无法读取目标的 skins.txt");
        ensure!(
            !skins.iter().any(|s| s.name.eq_ignore_ascii_case(name)),
            "种族重名 {name}"
        );
        // 声音和血迹沿用第一个种族
        let base = skins.first().context("skins.txt 是空的")?;
        let material = paints.iter().flatten().next().context("缺少材质")?;
        let corner = |x: f32, y: f32| Corner {
            position: [x, y, 0.],
            normal: [0., 0., 1.],
            uv: [0., 0.],
            weights: vec![],
        };
        // 发色数量是引擎取余数的除数，不能为 0
        // 引擎由左侧的名称推出右侧：手换掉末尾的 L，小腿换掉末尾的 _l
        for part in ["head", "calf_l", "calf_r", "handL", "handR"] {
            let label = format!("{name}_no_{part}");
            let mut shape = Shape::default();
            shape.triangle([corner(0., 0.), corner(1e-4, 0.), corner(0., 1e-4)]);
            let bytes = shape.encode(material, self.out.warband)?;
            self.out.insert("mesh", Record::new(&label, bytes));
            self.map("mesh", "", &label, "insert");
        }
        let voices = base.voices.iter();
        let voices: String = voices
            .map(|(kind, sound)| format!(" {kind} {sound} "))
            .collect();
        let [a, b] = base.blood;
        let count = base.voices.len();
        let id = table.push(&format!(
            "{name} 0\n {name} {name}_no_calf_l {name}_no_handL\n {name}_no_head 0 \n0\n\n0\n\n1  {material} \n1  {material} \n 1  {material} 4294967295 1 1  {material}  4294967295  \n {count} {voices}\n {skeleton} 1.000000 \n{a} {b}\n0\n\n"
        ));
        self.job.add(
            false,
            "skins.txt".into(),
            Some(&digest(&bytes)),
            Some(table.bytes()),
        )?;
        self.map("race", "", name, "insert");
        if id >= 16 {
            self.plan
                .warnings
                .insert("种族超过 16 个，只能用于 WSE2".into());
        }
        Ok(id)
    }

    /// 复制一件坐骑的属性，换成新模型。骨架由游戏内脚本按说明文件设置。
    fn mount(&mut self, name: &str, base: &str) -> Result<String> {
        let path = self.dst.root.join("item_kinds1.txt");
        let bytes = fs::read(path).context("目标没有 item_kinds1.txt")?;
        let mut table = rows::Rows::parse(&bytes, 1)?;
        let id = format!("itm_{name}");
        ensure!(
            !self.dst.roster.items.iter().any(|i| i.id == id),
            "物品重名 {id}"
        );
        let mesh = if self.out.records("mesh").any(|r| r.name == name) {
            name.to_owned()
        } else {
            format!("{name}.1")
        };
        let mut label = name.replace('_', " ");
        if let Some(first) = label.get_mut(..1) {
            first.make_ascii_uppercase();
        }
        let new = rows::mount(table.record(base)?, &id, &label, &mesh)?;
        table.push(&new);
        self.job.add(
            false,
            "item_kinds1.txt".into(),
            Some(&digest(&bytes)),
            Some(table.bytes()),
        )?;
        self.map("item", base, &id, "insert");
        self.plan.warnings.insert(
            "新物品加在表尾。按固定编号区间查找物品的脚本看不到它，由模块系统编译的 MOD 请同步修改 module_items.py"
                .into(),
        );
        Ok(id)
    }

    fn bodies(
        &mut self,
        name: &str,
        skeleton: &Skeleton,
        capsules: &[Option<Capsule>],
    ) -> Result<()> {
        let own = self.dst.root.join(BODIES);
        let (before, text) = if own.is_file() {
            let bytes = fs::read(own)?;
            (Some(digest(&bytes)), String::from_utf8(bytes)?)
        } else {
            let game = self.dst.game.as_ref().map(|g| g.join(BODIES));
            match game.filter(|p| p.is_file()) {
                Some(path) => (None, fs::read_to_string(path)?),
                None => {
                    self.plan
                        .warnings
                        .insert("找不到本体的 Data/skeleton_bodies.xml，没有写入受击范围".into());
                    return Ok(());
                }
            }
        };
        let text = bodies::put(&text, name, &skeleton.bones, capsules)?;
        self.job.add(
            false,
            BODIES.into(),
            before.as_deref(),
            Some(text.into_bytes()),
        )?;
        self.map("bodies", "", name, "insert");
        Ok(())
    }
}

/// 供游戏内脚本使用的说明：骨骼编号、动作区间、事件和受击范围。
fn card(
    name: &str,
    skeleton: &Skeleton,
    rows: &[Row],
    capsules: &[Option<Capsule>],
    race: Option<usize>,
    mount: Option<&str>,
) -> Result<String> {
    let mut out = String::from("return {\n\tformat = 1,\n");
    writeln!(
        out,
        "\tname = \"{name}\",\n\tskeleton = \"{}\",",
        skeleton.name
    )?;
    if let Some(race) = race {
        writeln!(out, "\trace = {race},")?;
    }
    if let Some(mount) = mount {
        writeln!(out, "\tmount = \"{mount}\",")?;
    }
    out.push_str("\tbones = {\n");
    for (i, (bone, capsule)) in skeleton.bones.iter().zip(capsules).enumerate() {
        write!(
            out,
            "\t\t[\"{}\"] = {{ id = {i}, parent = {}",
            bone.name, bone.parent
        )?;
        if let Some(c) = capsule {
            let [a, b, d] = c.from;
            let [x, y, z] = c.to;
            write!(
                out,
                ", from = {{ {a:.4}, {b:.4}, {d:.4} }}, to = {{ {x:.4}, {y:.4}, {z:.4} }}, radius = {:.4}",
                c.radius
            )?;
        }
        out.push_str(" },\n");
    }
    out.push_str("\t},\n\tactions = {\n");
    for row in rows {
        write!(
            out,
            "\t\t{} = {{ clip = \"{}\", first = {}, last = {}, seconds = {:.4}, cyclic = {}",
            row.name, row.clip, row.start, row.end, row.seconds, row.cyclic
        )?;
        if !row.events.is_empty() {
            out.push_str(", events = {");
            let span = f64::from(row.end - row.start);
            for (i, event) in row.events.iter().enumerate() {
                let at = if span == 0. {
                    0.
                } else {
                    f64::from(event.frame - row.start) / span
                };
                let comma = if i == 0 { "" } else { "," };
                write!(out, "{comma} {{ {at:.4}, \"{}\" }}", event.name)?;
            }
            out.push_str(" }");
        }
        out.push_str(" },\n");
    }
    out.push_str("\t},\n}\n");
    Ok(out)
}
