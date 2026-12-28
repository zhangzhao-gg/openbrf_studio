/*
 * [INPUT]: GLB、glTF、FBX 或 SMD，动作区间、事件和受击范围
 * [OUTPUT]: 新骨架、蒙皮网格、材质贴图、动画、动作表、受击范围和供 Lua 读取的说明
 * [POS]: 外来生物和机械的一次性导入，全部文件在同一次确认里写入
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    roles::{self, Role},
    shape::Shape,
    *,
};
use crate::{
    Clip, Skeleton,
    brf::encoded,
    import::{BONES, Grips, Lost, Machine, Model, Motion, Options, PALETTE, Paint, Scene, arrange},
    key,
    smd::Corner,
    warband::{ActionBlock, ActionTable, Capsule, bodies, rows},
};
use glam::Vec3;
use std::fmt::Write;

/// 受击范围文件，模组没有时从本体复制一份再加。
const BODIES: &str = bodies::FILE;
/// 动作头的 acf_enforce_lowerbody：同时播放两个动作时，这个动作只管下半身。
const LOWER: u32 = 0x100;
/// arf_use_walk_progress：步子的快慢跟着移动速度。
const PACED: u32 = 0x2000_0000;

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
    /// 导入时是文件里的动画名，修改动作表时是资源包里的动画名，不写时沿用原来的。
    pub clip: String,
    /// 修改动作表时改第几个变体，从 0 开始。
    pub variant: usize,
    pub start: Option<i32>,
    /// 不写时取动画的最后一帧。
    pub end: Option<i32>,
    /// 播放一遍的时长，不写时按原速。走和跑不写时长，步子的快慢跟着移动速度。
    pub seconds: Option<f64>,
    /// 循环播放。不写时站、走、跑循环，攻击、受击和死亡不循环，其余看首尾姿势是否相同。
    pub cyclic: Option<bool>,
    /// 从上一个动作过渡的帧数，0 到 254。
    pub blend: Option<u8>,
    /// 动作头的 acf 标志，见模块系统 header_animations.py。
    pub flags: u32,
    /// 动作头的 amf 标志，低位是优先级。不写时按用途取。
    pub master: Option<u32>,
    /// 其余 arf 标志，与过渡和循环合并。
    pub sequence: u32,
    /// 最多两个声音点，0 到 1。配合 arf_make_walk_sound 等标志使用。不写时沿用原来的，写空列表去掉。
    pub sounds: Option<Vec<f64>>,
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
    /// 拆成硬零件，做成一组场景物件。适合坦克、投石机和机关，不能与种族、坐骑同时用。
    pub machine: bool,
    /// 登记成种族，写入 skins.txt。
    pub race: bool,
    /// 登记成坐骑，写入 item_kinds1.txt。值是被复制属性的现有坐骑，例如 itm_saddle_horse。
    pub mount: Option<String>,
    /// 坐骑的背有多高，单位米。不写时取模型中间的最高点。
    pub seat: Option<f32>,
    /// 各种用途用哪个动作，例如 { "walk": "fox_walk" }。没有写的按名称猜。
    pub uses: BTreeMap<String, String>,
    /// 头和双手是哪根骨骼，用来挂头盔和武器。不写时按名称猜。
    #[serde(skip_serializing_if = "blank")]
    pub grips: Grips,
    /// 同名资源来自上次导入时替换它们，动作、种族和物品的编号不变。
    pub replace: bool,
}

fn blank(grips: &Grips) -> bool {
    *grips == Grips::default()
}

/// 上次导入写下的记录，重新导入时据此替换。与说明文件放在一起。
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub(super) struct Trace {
    format: u32,
    /// 来源文件名，不含所在目录。
    source: String,
    settings: Import,
    /// 资源种类到名称。
    records: BTreeMap<String, Vec<String>>,
    actions: Vec<String>,
    race: Option<String>,
    mount: Option<String>,
    #[serde(default)]
    props: Option<String>,
    /// 当时指定的材质和着色器。
    #[serde(default)]
    material: Option<String>,
    #[serde(default)]
    shader: Option<String>,
}

/// 从外来模型导入过的生物，内容来自上次导入的记录。
pub struct Creature {
    pub name: String,
    /// 来源文件名，不含所在目录。
    pub source: String,
    pub settings: Import,
    /// 写进动作表的动作，编号在重新导入后不变。
    pub actions: Vec<String>,
    /// 资源种类到名称。
    pub records: BTreeMap<String, Vec<String>>,
    /// 当时指定的材质和着色器。
    pub material: Option<String>,
    pub shader: Option<String>,
}

impl Creature {
    pub fn skeleton(&self) -> String {
        format!("skel_{}", self.name)
    }

    /// 模型写在哪个可以修改的资源包里。
    pub fn archive(&self, c: &Catalog) -> Option<String> {
        home(c, &self.records)
    }
}

fn home(c: &Catalog, records: &BTreeMap<String, Vec<String>>) -> Option<String> {
    let mesh = records.get("mesh")?.first()?;
    let own = |m: &&crate::Entry<crate::Mesh>| {
        m.record.name == *mesh && c.summary.archives[m.source].editable
    };
    let mesh = c.meshes.iter().find(own)?;
    Some(c.summary.archives[mesh.source].file.clone())
}

impl Catalog {
    /// 导入过的生物，按名称排列。记录已损坏的不列出。
    pub fn creatures(&self) -> Vec<Creature> {
        self.imported("lua/creatures")
    }

    /// 拆成零件导入过的机械，按名称排列。
    pub fn machines(&self) -> Vec<Creature> {
        self.imported("lua/machines")
    }

    fn imported(&self, folder: &str) -> Vec<Creature> {
        let folder = self.root.join(folder);
        let files = crate::project::files(&folder, "json").unwrap_or_default();
        let read = |(name, path): (String, PathBuf)| {
            let trace: Trace = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
            Some(Creature {
                name,
                source: trace.source,
                settings: trace.settings,
                actions: trace.actions,
                records: trace.records,
                material: trace.material,
                shader: trace.shader,
            })
        };
        files.into_iter().filter_map(read).collect()
    }
}

/// 原版马背和骑手骨盆的位置按这个高度制作。
const HORSE_BACK: f32 = 1.58;
/// 供形变使用的一个三角面，每个角带各种形变下的位置和法线。
type Face<'a> = (&'a [Corner; 3], [Vec<([f32; 3], [f32; 3])>; 3]);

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

/// 动画可用的帧范围和每帧时长。
struct Limits {
    low: i32,
    high: i32,
    step: f64,
    looped: bool,
}

/// 区间、时长和是否循环。
fn range(act: &Act, name: &str, limits: &Limits) -> Result<(i32, i32, f64, bool)> {
    let (low, high) = (limits.low, limits.high);
    let start = act.start.unwrap_or(low);
    let end = act.end.unwrap_or(high);
    ensure!(
        (low..=high).contains(&start) && (low..=high).contains(&end),
        "动作 {name} 的帧区间 {start}～{end} 超出 {low}～{high}"
    );
    let span = f64::from((end - start).abs());
    let seconds = act.seconds.unwrap_or(span.max(1.) * limits.step);
    ensure!(
        seconds.is_finite() && seconds > 0.,
        "动作 {name} 的时长需要大于 0"
    );
    let whole = (start, end) == (low, high);
    let cyclic = act.cyclic.unwrap_or(whole && limits.looped);
    for event in &act.events {
        ensure!(
            (start.min(end)..=start.max(end)).contains(&event.frame),
            "动作 {name} 的事件 {} 不在帧区间里",
            event.name
        );
        let mut letters = event.name.bytes();
        ensure!(
            !event.name.is_empty() && letters.all(|b| b.is_ascii_alphanumeric() || b == b'_'),
            "事件名只用英文、数字和下划线：{}",
            event.name
        );
    }
    Ok((start, end, seconds, cyclic))
}

/// 动作表的一行。`old` 是原来的一行，没有指定的列沿用它。
fn line(act: &Act, name: &str, clip: &str, limits: &Limits, old: Option<&str>) -> Result<String> {
    const CYCLIC: u32 = 0x1000_0000;
    let old: Vec<&str> = old.map_or(vec![], |l| l.split_whitespace().collect());
    let same = old.get(1).is_some_and(|c| c.eq_ignore_ascii_case(clip));
    let number = |i: usize| old.get(i).and_then(|v| v.parse::<i64>().ok());
    let mut act = act.clone();
    if same {
        act.start = act.start.or(number(2).map(|v| v as i32));
        act.end = act.end.or(number(3).map(|v| v as i32));
    }
    act.seconds = act.seconds.or(old.first().and_then(|v| v.parse().ok()));
    let flags = number(4).map(|v| v as u32);
    act.cyclic = act.cyclic.or(flags.map(|f| f & CYCLIC != 0));
    let (start, end, seconds, cyclic) = range(&act, name, limits)?;
    let blend = match (act.blend, flags) {
        (Some(blend), _) => u32::from(blend) + 1,
        (None, Some(flags)) => flags & 0xff,
        (None, None) => 4,
    };
    ensure!(blend < 256, "过渡最多 254 帧");
    let rest = if act.sequence == 0 {
        flags.unwrap_or(0)
    } else {
        act.sequence
    };
    let sequence = rest & !0xff & !CYCLIC | blend | if cyclic { CYCLIC } else { 0 };
    let sounds = match &act.sounds {
        Some(sounds) => pack(sounds)?,
        None => number(5).map_or(0, |v| v as u32),
    };
    let tail = if old.len() > 6 {
        old[6..].join(" ")
    } else {
        "0.000000 0.000000 0.000000  0.000000".into()
    };
    Ok(format!(
        "  {seconds:.6} {clip} {start} {end} {sequence} {sounds} {tail} "
    ))
}

fn row(act: &Act, name: String, clip: String, limits: &Limits, role: Role) -> Result<Row> {
    let (start, end, seconds, cyclic) = range(act, &name, limits)?;
    let master = act.master.unwrap_or(role.master(act.seconds.is_none()));
    let block = ActionBlock {
        name: name.clone(),
        lines: vec![
            format!(" {name} {} {master}  1", act.flags),
            line(act, &name, &clip, limits, None)?,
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
        let mut settings = self.req.import.clone().unwrap_or_default();
        // 机械的记录单独放，重新导入时不用再说明一次
        let saved = |folder: &str| self.dst.root.join(format!("lua/{folder}/{name}.json"));
        if settings.replace && !saved("creatures").is_file() && saved("machines").is_file() {
            settings.machine = true;
        }
        let folder = if settings.machine {
            "machines"
        } else {
            "creatures"
        };
        let trace = format!("lua/{folder}/{name}.json");
        let before = fs::read(self.dst.root.join(&trace)).ok();
        let mut old = Trace::default();
        if settings.replace {
            let bytes = before
                .as_ref()
                .context("没有上次导入的记录，请去掉 replace")?;
            old = serde_json::from_slice(bytes).context("上次导入的记录已损坏")?;
            // 只写了 replace 时沿用上次的全部设置，手工调过的区间和受击范围不会丢
            let fresh = Import {
                replace: true,
                machine: settings.machine,
                ..Import::default()
            };
            if settings == fresh {
                settings = std::mem::take(&mut old.settings);
            } else {
                // 种族和坐骑的编号已经被脚本和存档用着，不能随着重新导入消失
                let race = old.race.is_some() && !settings.race;
                let mount = old.mount.is_some() && settings.mount.is_none();
                settings.race |= race;
                if mount {
                    settings.mount = old.settings.mount.take();
                }
                if race || mount {
                    self.plan
                        .warnings
                        .insert("上次登记的种族和坐骑保留了下来。要去掉请撤销那次导入".into());
                }
            }
            settings.replace = false;
            if let Some(home) = home(self.dst, &old.records) {
                ensure!(
                    home == self.archive,
                    "上次导入写在 {home} 里，请改为这个资源包"
                );
            }
            for (kind, names) in &old.records {
                for name in names {
                    self.out.discard(kind, name);
                }
            }
        }
        if settings.machine {
            return self.parts(name, file, settings, old, before.as_deref(), trace);
        }
        let options = &settings.options;
        let (person, mount) = (settings.race, settings.mount.is_some());
        // 拿武器的两只手各加一个定位点
        let spare = if person { 2 } else { 0 };
        let scene = self.scene(file, options)?;
        let mut model = Model::new(scene, options, spare)?;
        if person || mount {
            arrange(
                &mut model,
                &settings.grips,
                person,
                mount,
                options.max_bones,
            )?;
        }
        let split = model.report.grips.as_ref().is_some_and(|g| g.split);
        let skeleton = format!("skel_{name}");
        let mut all = self.dst.skeletons.iter();
        let taken = all.any(|s| {
            s.record.name.eq_ignore_ascii_case(&skeleton) && !old.has("skeleton", &s.record.name)
        });
        ensure!(!taken, "骨架重名 {skeleton}");
        self.previous = old;
        let used = model.pieces.iter().map(|p| p.paint).collect();
        let paints = self.paints(name, &model.paints, &used)?;
        self.meshes(name, &model, &paints)?;
        let bones = Skeleton {
            name: skeleton.clone(),
            bones: std::mem::take(&mut model.bones),
        };
        self.out
            .insert("skeleton", Record::new(&skeleton, bones.encode()));
        self.map("skeleton", "", &skeleton, "insert");

        let mut clips = BTreeMap::new();
        for (i, motion) in model.motions.iter().enumerate() {
            // 动画名可以全是中文，这时用序号
            let base = match slug(&motion.name) {
                s if s.is_empty() => format!("{name}_{}", i + 1),
                s => format!("{name}_{s}"),
            };
            let mut label = base.clone();
            let mut n = 2;
            while clips.values().any(|c| *c == label) {
                label = format!("{base}_{n}");
                n += 1;
            }
            let known = |a: &crate::Entry<crate::Animation>| {
                a.record.name.eq_ignore_ascii_case(&label)
                    && !self.previous.has("skeleton_anim", &label)
            };
            ensure!(!self.dst.animations.iter().any(known), "动画重名 {label}");
            let data = clip(motion)?.encode();
            self.out.insert("skeleton_anim", Record::new(&label, data));
            self.map("animation", &motion.name, &label, "insert");
            clips.insert(motion.name.clone(), label);
        }
        let (rows, uses) = self.rows(name, &settings, &model.motions, &clips, split)?;
        let mut blocks: Vec<ActionBlock> = rows.iter().map(|r| r.block.clone()).collect();
        let mut riders = BTreeMap::new();
        if settings.mount.is_some() {
            let back = settings.seat.unwrap_or_else(|| back(&model));
            riders = self.riders(name, back - HORSE_BACK, &mut blocks)?;
        }
        self.table(name, blocks)?;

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
        let card = Card {
            name,
            skeleton: &bones,
            rows: &rows,
            capsules: &capsules,
            race: race.as_ref().map(|r| r.0),
            mount: mount.as_ref().map(|m| m.0.as_str()),
            riders: &riders,
            uses: &uses,
            shapes: &model.report.shapes,
            split,
        };
        let path = format!("lua/creatures/{name}.lua");
        let known = fs::read(self.dst.root.join(&path)).ok();
        let known = known.filter(|_| before.is_some()).map(|b| digest(&b));
        self.job.add(
            false,
            path,
            known.as_deref(),
            Some(card.text()?.into_bytes()),
        )?;
        let now = Trace {
            format: 1,
            source: crate::filename(file),
            settings,
            records: self.records(),
            actions: self.actions_written.clone(),
            race: race.map(|r| r.1),
            mount: mount.map(|m| m.1),
            props: None,
            material: self.req.material.clone(),
            shader: self.req.shader.clone(),
        };
        let before = before
            .filter(|_| self.previous.format > 0)
            .map(|b| digest(&b));
        self.job.add(
            false,
            trace,
            before.as_deref(),
            Some(serde_json::to_vec_pretty(&now)?),
        )?;
        self.settle();
        self.plan.report = Some(serde_json::to_value(&model.report)?);
        self.advise(&model.report, person);
        Ok(())
    }

    /// 读取模型文件，提示没有带进来的动画。
    fn scene(&mut self, file: &std::path::Path, options: &Options) -> Result<Scene> {
        let scene = Scene::open(file, options.fps)?;
        for name in &scene.morphs {
            self.plan
                .warnings
                .insert(format!("动画 {name} 只改变形变，没有带动骨骼，没有导入"));
        }
        Ok(scene)
    }

    fn parts(
        &mut self,
        name: &str,
        file: &std::path::Path,
        settings: Import,
        old: Trace,
        before: Option<&[u8]>,
        trace: String,
    ) -> Result<()> {
        ensure!(
            !settings.race && settings.mount.is_none(),
            "拆成零件的机械不能同时登记成种族或坐骑"
        );
        let props = old.props.clone();
        let again = old.format > 0;
        self.previous = old;
        let options = &settings.options;
        let scene = self.scene(file, options)?;
        let (machine, paints) = Machine::split(scene, options)?;
        let used = machine
            .blocks
            .iter()
            .flat_map(|b| b.faces.iter().map(|f| f.0));
        let used = used.collect();
        // 场景物件用静态着色器
        let paints = self.paints(name, &paints, &used)?;
        let rows = self.machine(name, &machine, &paints, props.as_deref())?;
        let path = format!("lua/machines/{name}.lua");
        let known = fs::read(self.dst.root.join(&path)).ok().filter(|_| again);
        let known = known.map(|b| digest(&b));
        let text = super::machine::card(name, &machine)?;
        self.job
            .add(false, path, known.as_deref(), Some(text.into_bytes()))?;
        let frames: Vec<_> = machine
            .courses
            .iter()
            .map(|c| json!({"name": c.name, "frames": c.frames.len(), "seconds": c.seconds, "looped": c.looped}))
            .collect();
        self.settle();
        self.plan.report = Some(json!({
            "parts": machine.blocks.iter().map(|b| &b.name).collect::<Vec<_>>(),
            "size": machine.size,
            "clips": frames,
        }));
        let now = Trace {
            format: 1,
            source: crate::filename(file),
            settings,
            records: self.records(),
            props: Some(rows),
            material: self.req.material.clone(),
            shader: self.req.shader.clone(),
            ..Trace::default()
        };
        let before = before.filter(|_| again).map(digest);
        self.job.add(
            false,
            trace,
            before.as_deref(),
            Some(serde_json::to_vec_pretty(&now)?),
        )
    }

    /// 上次导入就有的内容是修改，不是新增。
    fn settle(&mut self) {
        let old = &self.previous;
        for row in &mut self.plan.mapping {
            let to = row["to"].as_str().unwrap_or_default();
            let known = match row["kind"].as_str().unwrap_or_default() {
                "animation" => old.has("skeleton_anim", to),
                "bodies" => old.records.contains_key("skeleton"),
                "race" => old.race.is_some(),
                "item" => old.mount.is_some(),
                "prop" => old.props.is_some(),
                kind => old.has(kind, to),
            };
            if known && row["action"] == "insert" {
                row["action"] = json!("update");
            }
        }
    }

    /// 这次写进资源包的记录，下次重新导入时据此替换。
    fn records(&self) -> BTreeMap<String, Vec<String>> {
        let mut records: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for row in &self.plan.mapping {
            let kind = match row["kind"].as_str() {
                Some("animation") => "skeleton_anim",
                Some(kind @ ("mesh" | "material" | "texture" | "skeleton" | "body")) => kind,
                _ => continue,
            };
            let list = records.entry(kind.to_owned()).or_default();
            list.push(row["to"].as_str().unwrap_or_default().to_owned());
        }
        records
    }

    /// 修改动作表里已有的动作，或用现有动画新建动作。
    pub fn acts(&mut self) -> Result<()> {
        let acts = self.req.import.as_ref().and_then(|i| i.actions.as_ref());
        let acts = acts
            .filter(|a| !a.is_empty())
            .context("请提供要修改的动作")?;
        let bytes = fs::read(self.dst.root.join("actions.txt")).context("目标没有 actions.txt")?;
        let mut table = ActionTable::parse(&bytes)?;
        for act in acts {
            let known = table.blocks.iter().find(|b| b.name == act.name);
            // 不写动画时沿用这个动作现在用的
            let clip = match (act.clip.as_str(), known) {
                ("", Some(block)) => block.plays(act.variant)?,
                (clip, _) => clip.to_owned(),
            };
            let mut all = self.dst.animations.iter().enumerate().rev();
            let found = all.find(|(_, a)| a.record.name.eq_ignore_ascii_case(&clip));
            let (id, found) = found.with_context(|| format!("找不到动画 {clip}"))?;
            let data = self.dst.clip(id)?;
            let keys = data.rotations.iter().flatten().map(|k| k.0);
            let (low, high) = (keys.clone().min().unwrap_or(0), keys.max().unwrap_or(0));
            let limits = Limits {
                low,
                high,
                step: 1. / 30.,
                looped: false,
            };
            let known = table.blocks.iter_mut().find(|b| b.name == act.name);
            let verb = if let Some(block) = known {
                block.edit(act.variant, |old| {
                    line(act, &act.name, &found.record.name, &limits, Some(old))
                })?;
                if act.flags != 0 || act.master.is_some() {
                    block.mark((act.flags != 0).then_some(act.flags), act.master)?;
                }
                "update"
            } else {
                ensure!(
                    slug(&act.name) == act.name,
                    "动作名只用小写英文、数字和下划线"
                );
                let new = row(
                    act,
                    act.name.clone(),
                    found.record.name.clone(),
                    &limits,
                    Role::Other,
                )?;
                table.put(new.block)?;
                "insert"
            };
            self.map("action", &clip, &act.name, verb);
        }
        self.job.add(
            false,
            "actions.txt".into(),
            Some(&digest(&bytes)),
            Some(table.bytes()),
        )?;
        self.plan.warnings.insert(
            "由模块系统编译的 MOD 请同步修改 module_animations.py，否则下次编译会覆盖".into(),
        );
        Ok(())
    }

    /// 修改一副现有骨架的受击范围。
    pub fn capsules(&mut self) -> Result<()> {
        let name = self.req.skeleton.as_deref().context("请指定骨架")?;
        let mut all = self.dst.skeletons.iter().rev();
        let skeleton = all.find(|s| s.record.name.eq_ignore_ascii_case(name));
        let skeleton = &skeleton
            .with_context(|| format!("找不到骨架 {name}"))?
            .record;
        let import = self.req.import.as_ref();
        let wanted = import.map(|i| &i.bodies).filter(|b| !b.is_empty());
        let mut changes = BTreeMap::new();
        for (bone, capsule) in wanted.context("请提供要修改的受击范围")? {
            let mut bones = skeleton.bones.iter();
            let at = bones.position(|b| b.name.eq_ignore_ascii_case(bone));
            changes.insert(
                at.with_context(|| format!("骨架没有骨骼 {bone}"))?,
                *capsule,
            );
        }
        let (before, text) = self
            .body_text()?
            .context("找不到 Data/skeleton_bodies.xml")?;
        let text = bodies::edit(&text, &skeleton.name, &changes)?;
        self.job.add(
            false,
            BODIES.into(),
            before.as_deref(),
            Some(text.into_bytes()),
        )?;
        self.map("bodies", "", &skeleton.name, "update");
        Ok(())
    }

    /// 模组自己的受击范围，没有时取本体的一份。
    fn body_text(&self) -> Result<Option<(Option<String>, String)>> {
        let own = self.dst.root.join(BODIES);
        if own.is_file() {
            let bytes = fs::read(own)?;
            return Ok(Some((Some(digest(&bytes)), String::from_utf8(bytes)?)));
        }
        let game = self.dst.game.as_ref().map(|g| g.join(BODIES));
        let Some(path) = game.filter(|p| p.is_file()) else {
            return Ok(None);
        };
        Ok(Some((None, fs::read_to_string(path)?)))
    }

    fn advise(&mut self, report: &crate::import::Report, person: bool) {
        let mut say = |text: String| self.plan.warnings.insert(text);
        if report.bones > BONES {
            say(format!(
                "骨架有 {} 根骨骼，超过 WSE2 的 {BONES} 根。游戏要装有插件加载器 1.1 的 limits 插件，没有装会报 Too many bones in mesh 后退出",
                report.bones
            ));
        } else if report.bones > 32 {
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
        if let Some(grips) = &report.grips {
            let parts = [
                ("头", &grips.head),
                ("左手", &grips.left_hand),
                ("右手", &grips.right_hand),
            ];
            let unknown = parts.iter().filter(|p| p.1.is_none()).map(|p| p.0);
            let unknown: Vec<_> = unknown.collect();
            if person && !unknown.is_empty() {
                say(format!(
                    "没有认出{}，挂在那里的头盔或武器会出现在身体中间。需要时请指定是哪根骨骼",
                    unknown.join("、")
                ));
            }
            if let Some(turn) = grips.turn {
                say(format!(
                    "模型没有面朝前方，请在现在的朝向上再转 {turn:.0} 度"
                ));
            }
            if !grips.missing.is_empty() {
                say("骨骼已满，武器和头盔的朝向可能不对。请减少骨骼".into());
            }
        }
        let height = report.size[2];
        if !(0.2..=30.).contains(&height) {
            say(format!("模型高 {height:.2} 米，请用 height 指定合适的高度"));
        }
    }

    /// 每种材质转出一张贴图和一个材质，返回材质名。
    fn paints(
        &mut self,
        name: &str,
        paints: &[Paint],
        used: &BTreeSet<usize>,
    ) -> Result<Vec<Option<String>>> {
        let mut out = vec![None; paints.len()];
        for (i, paint) in paints.iter().enumerate() {
            if !used.contains(&i) {
                continue;
            }
            if let Some(lost) = paint.lost.as_ref().filter(|_| self.req.material.is_none()) {
                let name = &paint.name;
                self.plan.warnings.insert(match lost {
                    Lost::File(file) => format!(
                        "没有找到材质 {name} 的贴图 {file}，用纯色代替。请把贴图放在模型旁边"
                    ),
                    Lost::Kind(kind) => format!(
                        "材质 {name} 的贴图格式 {kind} 读不了，用纯色代替。请把贴图换成 PNG 或 JPEG 再导出模型"
                    ),
                });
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
            let ours = self.previous.has("material", &label);
            let known = self.dst.materials.contains_key(&label);
            ensure!(!known || ours, "目标已有材质 {label}，请换一个名称");
            let mut files = self.dst.textures.all();
            let file = files.find(|p| key(&crate::filename(p)) == key(&label));
            let before = match file {
                Some(path) => {
                    ensure!(ours, "目标已有贴图 {label}.dds，请换一个名称");
                    Some(digest(&fs::read(path)?))
                }
                None => None,
            };
            let dds = crate::dds::encode(paint.image.as_deref(), paint.color, paint.cutout)
                .with_context(|| format!("材质 {} 的贴图", paint.name))?;
            self.job.add(
                false,
                format!("Textures/{label}.dds"),
                before.as_deref(),
                Some(dds),
            )?;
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
            let pieces = || model.pieces.iter().filter(|p| p.paint == i);
            let far = |face: &Face| {
                let mut links = face.0.iter().flat_map(|c| &c.weights);
                links.any(|(bone, _)| *bone >= PALETTE)
            };
            // 有形变的部分单独成分件，其余顶点不必保存形变帧
            let plain = pieces().filter(|p| p.shapes.is_empty());
            let plain = plain
                .flat_map(|p| &p.triangles)
                .map(|f| (f, Default::default()));
            let shaped = pieces().filter(|p| !p.shapes.is_empty()).flat_map(deformed);
            let (slow, fast): (Vec<Face>, Vec<Face>) = plain.partition(far);
            let (far_shaped, shaped): (Vec<Face>, Vec<Face>) = shaped.partition(far);
            for (faces, slow) in [
                (fast, false),
                (slow, true),
                (shaped, false),
                (far_shaped, true),
            ] {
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
                    for (corners, moved) in chunk {
                        shape.deformed((*corners).clone(), moved.clone());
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
                !meshes.any(|m| m.record.name.eq_ignore_ascii_case(&part))
                    || self.previous.has("mesh", &part),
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
        split: bool,
    ) -> Result<(Vec<Row>, BTreeMap<String, String>)> {
        let every = || {
            let act = |m: &Motion| Act {
                name: clips[&m.name].clone(),
                clip: m.name.clone(),
                ..Act::default()
            };
            motions.iter().map(act).collect()
        };
        let acts = settings.actions.clone().unwrap_or_else(every);
        let label = |act: &Act| {
            if act.name.starts_with(name) {
                act.name.clone()
            } else {
                format!("{name}_{}", act.name)
            }
        };
        let labels: Vec<_> = acts.iter().map(label).collect();
        for (use_, action) in &settings.uses {
            ensure!(
                labels.contains(action),
                "用途 {use_} 指向不存在的动作 {action}"
            );
        }
        let uses = roles::uses(name, &labels, &settings.uses);
        let mut out: Vec<Row> = vec![];
        for (act, label) in acts.iter().zip(labels) {
            ensure!(
                slug(&label) == label,
                "动作名只用小写英文、数字和下划线：{}",
                act.name
            );
            ensure!(!out.iter().any(|r| r.name == label), "动作重名 {label}");
            let motion = motions.iter().find(|m| m.name == act.clip);
            let motion = motion
                .with_context(|| format!("动作 {label} 引用了没有导入的动画 {}", act.clip))?;
            let last = i32::try_from(motion.frames.len())? - 1;
            let limits = Limits {
                low: 0,
                high: last,
                step: motion.seconds / f64::from(last.max(1)),
                looped: motion.looped,
            };
            let mut act = act.clone();
            let whole = act.start.is_none() && act.end.is_none();
            let role = roles::role(name, &label, &uses);
            let cyclic = role.cyclic(whole && motion.looped);
            act.cyclic = act.cyclic.or(Some(cyclic));
            // 走和跑只管腿，攻击放在另一个通道时上半身才能同时动
            if split && act.flags == 0 && act.cyclic == Some(true) {
                act.flags = LOWER;
            }
            if role == Role::Move && act.seconds.is_none() {
                act.sequence |= PACED;
            }
            out.push(row(&act, label, clips[&act.clip].clone(), &limits, role)?);
        }
        Ok((out, uses))
    }

    /// 写入动作表。上次导入过的动作在原位替换，已经不在模型里的保留编号，改播第一个动作。
    fn table(&mut self, name: &str, blocks: Vec<ActionBlock>) -> Result<()> {
        let path = self.dst.root.join("actions.txt");
        if blocks.is_empty() {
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
        let first = blocks[0].clone();
        for block in &blocks {
            let known = table.blocks.iter().any(|b| b.name == block.name);
            ensure!(
                !known || self.previous.actions.contains(&block.name),
                "目标已有动作 {}",
                block.name
            );
        }
        self.actions_written = blocks.iter().map(|b| b.name.clone()).collect();
        for block in blocks {
            let (label, clip) = (block.name.clone(), block.clip().to_owned());
            let verb = if table.put(block)? {
                "update"
            } else {
                "insert"
            };
            self.map("action", &clip, &label, verb);
        }
        for gone in std::mem::take(&mut self.previous.actions) {
            if self.actions_written.contains(&gone) {
                continue;
            }
            let mut block = first.clone();
            block.lines[0] = block.lines[0].replacen(&first.name, &gone, 1);
            block.name.clone_from(&gone);
            table.put(block)?;
            self.plan.warnings.insert(format!(
                "动作 {gone} 已不在 {name} 里，保留它的编号并改播 {}",
                first.name
            ));
            self.actions_written.push(gone);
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

    /// 原版骑乘动画把骑手抬到马背的高度。给高矮不同的坐骑复制一套，整体上下平移。
    /// 返回原动作到新动作的对应。
    fn riders(
        &mut self,
        name: &str,
        shift: f32,
        blocks: &mut Vec<ActionBlock>,
    ) -> Result<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        let path = self.dst.root.join("actions.txt");
        if shift.abs() < 0.02 || !path.is_file() {
            return Ok(out);
        }
        let table = ActionTable::parse(&fs::read(path)?)?;
        let rides = table
            .blocks
            .into_iter()
            // 名称要写进 Lua 文件，奇怪的名字不复制
            .filter(|b| slug(&b.name) == b.name)
            .filter(|b| b.name.starts_with("ride_") || b.name.starts_with("lancer_ride_"));
        let rides: Vec<_> = rides.collect();
        // 只复制用到的帧，有的骑乘动作取自几万帧的公用动画
        let mut spans: BTreeMap<String, (i32, i32)> = BTreeMap::new();
        for (clip, start, end) in rides.iter().flat_map(ActionBlock::spans) {
            let (low, high) = (start.min(end), start.max(end));
            let span = spans.entry(clip).or_insert((low, high));
            *span = (span.0.min(low), span.1.max(high));
        }
        let mut names = BTreeMap::new();
        for (clip, (low, high)) in spans {
            let mut all = self.dst.animations.iter().enumerate().rev();
            let Some((id, _)) = all.find(|(_, a)| a.record.name.eq_ignore_ascii_case(&clip)) else {
                self.plan
                    .warnings
                    .insert(format!("找不到骑乘动画 {clip}，骑手的高度可能不对"));
                continue;
            };
            let mut data = self.dst.clip(id)?;
            for track in &mut data.rotations {
                trim(track, low, high);
            }
            trim(&mut data.translation, low, high);
            if data.translation.is_empty() {
                data.translation.push((low, [0.; 3]));
            }
            for key in &mut data.translation {
                key.1[2] += shift;
            }
            let label = format!("{name}_on_{}", clip.to_ascii_lowercase());
            self.out
                .insert("skeleton_anim", Record::new(&label, data.encode()));
            self.map("animation", &clip, &label, "insert");
            names.insert(clip.to_ascii_lowercase(), label);
        }
        for mut ride in rides {
            ride.rename(|old| names.get(&old.to_ascii_lowercase()).cloned());
            let label = format!("{name}_{}", ride.name);
            ride.lines[0] = ride.lines[0].replacen(&ride.name, &label, 1);
            out.insert(std::mem::replace(&mut ride.name, label.clone()), label);
            blocks.push(ride);
        }
        Ok(out)
    }

    /// 头、手、小腿都由身体网格代替，各用一个看不见的小三角。返回种族编号和写入的原文。
    fn race(
        &mut self,
        name: &str,
        skeleton: &str,
        paints: &[Option<String>],
    ) -> Result<(usize, String)> {
        let path = self.dst.root.join("skins.txt");
        let bytes = fs::read(path).context("目标没有 skins.txt")?;
        let mut table = rows::Rows::parse(&bytes, 1)?;
        let skins = &self.dst.roster.skins;
        ensure!(skins.len() == table.len(), "无法读取目标的 skins.txt");
        let known = skins.iter().position(|s| s.name.eq_ignore_ascii_case(name));
        ensure!(
            known.is_none() || self.previous.race.is_some(),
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
        let text = format!(
            "{name} 0\n {name} {name}_no_calf_l {name}_no_handL\n {name}_no_head 0 \n0\n\n0\n\n1  {material} \n1  {material} \n 1  {material} 4294967295 1 1  {material}  4294967295  \n {count} {voices}\n {skeleton} 1.000000 \n{a} {b}\n0\n\n"
        );
        let id = match (known, &self.previous.race) {
            (Some(id), Some(old)) => {
                table.replace(old, &text)?;
                id
            }
            _ => table.push(&text),
        };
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
        Ok((id, text))
    }

    /// 复制一件坐骑的属性，换成新模型。骨架由游戏内脚本按说明文件设置。
    fn mount(&mut self, name: &str, base: &str) -> Result<(String, String)> {
        let path = self.dst.root.join("item_kinds1.txt");
        let bytes = fs::read(path).context("目标没有 item_kinds1.txt")?;
        let mut table = rows::Rows::parse(&bytes, 1)?;
        let id = format!("itm_{name}");
        let known = self.dst.roster.items.iter().any(|i| i.id == id);
        ensure!(!known || self.previous.mount.is_some(), "物品重名 {id}");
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
        match &self.previous.mount {
            Some(old) if known => table.replace(old, &new)?,
            _ => {
                table.push(&new);
            }
        }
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
        Ok((id, new))
    }

    fn bodies(
        &mut self,
        name: &str,
        skeleton: &Skeleton,
        capsules: &[Option<Capsule>],
    ) -> Result<()> {
        let Some((before, text)) = self.body_text()? else {
            self.plan
                .warnings
                .insert("找不到本体的 Data/skeleton_bodies.xml，没有写入受击范围".into());
            return Ok(());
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
struct Card<'a> {
    name: &'a str,
    skeleton: &'a Skeleton,
    rows: &'a [Row],
    capsules: &'a [Option<Capsule>],
    race: Option<usize>,
    mount: Option<&'a str>,
    riders: &'a BTreeMap<String, String>,
    uses: &'a BTreeMap<String, String>,
    shapes: &'a [String],
    split: bool,
}

impl Card<'_> {
    fn text(&self) -> Result<String> {
        let mut out = String::from("return {\n\tformat = 1,\n");
        writeln!(
            out,
            "\tname = \"{}\",\n\tskeleton = \"{}\",",
            self.name, self.skeleton.name
        )?;
        if let Some(race) = self.race {
            writeln!(out, "\trace = {race},")?;
        }
        if self.split {
            out.push_str("\tsplit = true,\n");
        }
        if let Some(mount) = self.mount {
            writeln!(out, "\tmount = \"{}\",", quoted(mount))?;
        }
        for (label, map) in [("uses", self.uses), ("riders", self.riders)] {
            if map.is_empty() {
                continue;
            }
            writeln!(out, "\t{label} = {{")?;
            for (key, value) in map {
                let (key, value) = (quoted(key), quoted(value));
                writeln!(out, "\t\t[\"{key}\"] = \"{value}\",")?;
            }
            out.push_str("\t},\n");
        }
        if !self.shapes.is_empty() {
            out.push_str("\tshapes = {\n");
            for (i, shape) in self.shapes.iter().enumerate() {
                writeln!(out, "\t\t[\"{}\"] = {},", quoted(shape), (i + 1) * 10)?;
            }
            out.push_str("\t},\n");
        }
        out.push_str("\tbones = {\n");
        let bones = self.skeleton.bones.iter().zip(self.capsules);
        for (i, (bone, capsule)) in bones.enumerate() {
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
        for row in self.rows {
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
}

/// 放进 Lua 字符串。来源文件里的名称可以含有任意字符。
pub(super) fn quoted(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            c if c.is_control() => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

impl Trace {
    pub(super) fn has(&self, kind: &str, name: &str) -> bool {
        let names = self.records.get(kind).into_iter().flatten();
        names.clone().any(|n| n.eq_ignore_ascii_case(name))
    }
}

/// 模型中间一段的最高点，骑手坐在那里。
fn back(model: &Model) -> f32 {
    let points = || {
        model
            .pieces
            .iter()
            .flat_map(|p| p.triangles.iter().flatten())
    };
    let reach = |axis: usize| points().map(|c| c.position[axis].abs()).fold(0., f32::max);
    let (wide, long) = (reach(0) * 0.5, reach(1) * 0.12);
    let near = points().filter(|c| c.position[0].abs() <= wide && c.position[1].abs() <= long);
    let top = near
        .map(|c| c.position[2])
        .fold(f32::NEG_INFINITY, f32::max);
    if top.is_finite() { top } else { HORSE_BACK }
}

fn trim<T>(keys: &mut Vec<(i32, T)>, low: i32, high: i32) {
    // 两端各留一个关键帧，区间边缘的插值不变
    let first = keys.iter().rposition(|k| k.0 <= low).unwrap_or(0);
    let last = keys.iter().position(|k| k.0 >= high);
    let last = last.unwrap_or(keys.len().saturating_sub(1));
    if first <= last && last < keys.len() {
        keys.truncate(last + 1);
        keys.drain(..first);
    }
}

fn deformed(piece: &crate::import::Piece) -> impl Iterator<Item = Face<'_>> {
    let corner = |i: usize| piece.shapes.iter().map(|s| s[i]).collect::<Vec<_>>();
    let faces = piece.triangles.iter().enumerate();
    faces.map(move |(i, face)| (face, [corner(i * 3), corner(i * 3 + 1), corner(i * 3 + 2)]))
}
