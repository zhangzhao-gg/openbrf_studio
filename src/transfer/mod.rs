/*
 * [INPUT]: Catalog 及其本体查找范围、资源操作和可选确认令牌
 * [OUTPUT]: transfer、资源映射与逐文件计划
 * [POS]: 桌面与命令行共用的资源编辑入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

mod action;
mod clipboard;
mod copy;
mod journal;
mod local;
mod machine;
mod merge;
mod model;
mod obj;
mod roles;
mod shape;
mod smd;
mod texture;
use crate::{
    Catalog,
    brf::{Archive, Record},
    edit::digest,
    parallel,
};
use anyhow::{Context, Result, bail, ensure};
pub use clipboard::Clipboard;
use journal::Job;
pub use merge::{Merge, Pack, new_module};
pub use model::{Act, Creature, Event, Import};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "snake_case")]
pub enum Op {
    New,
    SaveAs,
    Copy,
    Full,
    Cut,
    /// 动作及其引用的动画
    Action,
    Duplicate,
    Rename,
    Delete,
    Material,
    Update,
    Dds,
    Obj,
    /// 蒙皮模型或骨骼动画
    Smd,
    /// 带骨骼动画的外来模型，新建骨架
    Model,
    /// 修改或新建动作表里的动作
    Acts,
    /// 修改骨架的受击范围
    Bodies,
    /// 把物品和兵种连同定义合并进来
    Merge,
    Undo,
    Redo,
}
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Pick {
    pub meshes: Vec<usize>,
    pub materials: Vec<usize>,
    pub textures: Vec<usize>,
    pub items: Vec<usize>,
    pub actions: Vec<usize>,
    pub troop: Option<usize>,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub op: Op,
    #[serde(default)]
    pub archive: String,
    #[serde(default)]
    pub create: bool,
    pub source: Option<PathBuf>,
    pub source_game: Option<PathBuf>,
    pub stamp: Option<String>,
    #[serde(default)]
    pub pick: Pick,
    pub name: Option<String>,
    pub file: Option<PathBuf>,
    pub material: Option<String>,
    pub shader: Option<String>,
    pub maps: Option<[String; 5]>,
    pub flags: Option<u32>,
    pub specular: Option<[f32; 4]>,
    pub warband: Option<bool>,
    /// SMD 对应的骨架，省略时按骨骼名称判断。请求可以写成数组，新字段只加在末尾并带默认值
    #[serde(default)]
    pub skeleton: Option<String>,
    /// 导入外来模型的选项、动作和受击范围
    #[serde(default)]
    pub import: Option<Import>,
    /// 要合并的物品和兵种
    #[serde(default)]
    pub merge: Option<Merge>,
}
impl Request {
    pub fn new(op: Op) -> Self {
        Self {
            op,
            archive: String::new(),
            create: false,
            source: None,
            source_game: None,
            stamp: None,
            pick: Pick::default(),
            name: None,
            file: None,
            material: None,
            shader: None,
            maps: None,
            flags: None,
            specular: None,
            warband: None,
            skeleton: None,
            import: None,
            merge: None,
        }
    }
}

/// 从磁盘重新打开目标 MOD 再计划或写入。界面显示的内容过期时拒绝。
pub fn transfer_current(shown: &Catalog, request: &Request, token: Option<&str>) -> Result<Plan> {
    let (root, game) = shown.directories();
    let fresh = Catalog::open(root, game)?;
    ensure!(
        stamp(shown)? == stamp(&fresh)?,
        "资源目录已变化，请先重新扫描"
    );
    transfer(&fresh, request, token)
}

#[derive(Default, Serialize)]
pub struct Plan {
    pub token: String,
    pub applied: bool,
    pub files: Vec<journal::Change>,
    pub mapping: Vec<Value>,
    pub items: Vec<Value>,
    pub troop: Option<Value>,
    pub warnings: BTreeSet<String>,
    /// 外来模型的骨骼数、误差等检查结果
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report: Option<Value>,
    pub source: PathBuf,
    pub target: PathBuf,
}
struct Work<'a> {
    req: &'a Request,
    src: &'a Catalog,
    dst: &'a Catalog,
    job: Job<'a>,
    plan: Plan,
    input: BTreeMap<usize, Archive>,
    edits: BTreeMap<usize, Archive>,
    out: Archive,
    new: bool,
    version: Option<bool>,
    archive: String,
    materials: BTreeMap<(usize, usize), String>,
    textures: BTreeMap<(String, u32, Vec<PathBuf>), String>,
    occupied: BTreeSet<String>,
    shaders: BTreeSet<String>,
    /// 重新导入时，上次写下的记录
    previous: model::Trace,
    actions_written: Vec<String>,
    /// 目标的效果文件，第一次用到时读取
    effects: Option<std::rc::Rc<Vec<Vec<u8>>>>,
}

fn safe_file(name: &str) -> Result<()> {
    let stem = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    ensure!(
        !stem.is_empty()
            && name.len() <= 240
            && !name.contains(['/', '\\', ':', '<', '>', '|', '*', '?', '"'])
            && !name.chars().any(char::is_control)
            && !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            && !((stem.starts_with("COM") || stem.starts_with("LPT"))
                && stem.len() == 4
                && stem.as_bytes()[3].is_ascii_digit()),
        "不安全的文件名 {name}"
    );
    Ok(())
}
fn valid(name: &str) -> Result<()> {
    safe_file(name)?;
    ensure!(
        name.trim() == name && name.len() < 240 && !name.eq_ignore_ascii_case("none"),
        "资源名称无效"
    );
    Ok(())
}
fn none(s: &str) -> bool {
    s.is_empty() || s.eq_ignore_ascii_case("none")
}
fn read(c: &Catalog, id: usize) -> Result<Archive> {
    let bank = c.summary.archives.get(id).context("资源包编号无效")?;
    let bytes = fs::read(&bank.path)?;
    ensure!(digest(&bytes) == bank.digest()?, "资源已改变，请重新扫描");
    Archive::read(&bytes)
}
pub fn stamp(c: &Catalog) -> Result<String> {
    let files = parallel::map(&c.summary.archives, |a| Ok((&a.file, a.digest()?)))
        .into_iter()
        .collect::<Result<Vec<_>>>()?;
    Ok(digest(&serde_json::to_vec(&(
        files,
        &c.roster.items,
        &c.roster.troops,
        &c.images,
        &c.roster.actions,
    ))?))
}

impl Work<'_> {
    fn input(&mut self, id: usize) -> Result<&Archive> {
        if let std::collections::btree_map::Entry::Vacant(slot) = self.input.entry(id) {
            slot.insert(read(self.src, id)?);
        }
        Ok(&self.input[&id])
    }
    fn map(&mut self, kind: &str, from: &str, to: &str, action: &str) {
        self.plan
            .mapping
            .push(json!({"kind":kind,"from":from,"to":to,"action":action}));
    }
    fn open_output(&mut self) -> Result<()> {
        let name = &self.req.archive;
        self.archive = name.clone();
        safe_file(name)?;
        ensure!(
            name.to_ascii_lowercase().ends_with(".brf"),
            "目标需要 .brf 扩展名"
        );
        if self.new {
            let stem = &name[..name.len() - 4];
            ensure!(
                stem.bytes()
                    .all(|v| v.is_ascii_alphanumeric() || b"_-.".contains(&v))
                    && !stem.to_ascii_lowercase().starts_with("core_"),
                "新包名请使用英文、数字、点、横线和下划线，避开 core_"
            );
            ensure!(
                !crate::project::files(&self.dst.root.join("Resource"), "brf")?
                    .contains_key(&stem.to_ascii_lowercase()),
                "目标 BRF 已存在"
            );
            // 合并的内容来自各种来源，统一成战团格式
            let merge = self.req.op == Op::Merge;
            self.version = self.req.warband.or(merge.then_some(true));
            self.out = Archive::empty(self.version.unwrap_or(true));
        } else {
            let (i, _) = self
                .dst
                .summary
                .archives
                .iter()
                .enumerate()
                .find(|(_, a)| a.editable && a.file == *name)
                .context("目标必须是已加载的 MOD 资源包")?;
            self.out = read(self.dst, i)?;
            self.version = Some(self.out.warband);
        }
        Ok(())
    }
    fn register(&mut self) -> Result<()> {
        let stem = &self.archive[..self.archive.len() - 4];
        let mut data = fs::read(self.dst.root.join("module.ini"))?;
        let text = String::from_utf8_lossy(&data);
        if crate::project::directives(&text)
            .any(|(_, local, n)| local && n.eq_ignore_ascii_case(stem))
        {
            return Ok(());
        }
        let end = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let before = digest(&data);
        if !data.is_empty() && !data.ends_with(b"\n") {
            data.extend(end.as_bytes());
        }
        data.extend(format!("load_mod_resource = {stem}{end}").as_bytes());
        self.job
            .add(false, "module.ini".into(), Some(&before), Some(data))
    }
    /// 把目标资源包加入计划，新包同时注册到 module.ini。
    fn store_output(&mut self) -> Result<()> {
        let mut archives = self.dst.summary.archives.iter();
        let before = archives
            .find(|a| a.editable && a.file == self.archive)
            .map(|a| a.digest())
            .transpose()?;
        if !self.new
            || self.plan.mapping.iter().any(|v| v["action"] != "reuse")
            || matches!(self.req.op, Op::New | Op::SaveAs)
        {
            self.job.add(
                false,
                format!("Resource/{}", self.archive),
                before,
                Some(self.out.bytes()?),
            )?;
            if self.new && self.req.op != Op::SaveAs {
                self.register()?;
            }
        }
        Ok(())
    }
    fn build(&mut self) -> Result<()> {
        use Op::*;
        match self.req.op {
            Undo | Redo => return self.job.restore(self.req.op == Redo),
            Rename | Delete | Update => self.local()?,
            Action => self.actions()?,
            Acts => self.acts()?,
            Bodies => self.capsules()?,
            _ => {
                self.open_output()?;
                match self.req.op {
                    New => {}
                    SaveAs => {
                        let id = self
                            .src
                            .summary
                            .archives
                            .iter()
                            .position(|a| Some(&a.file) == self.req.name.as_ref() && a.editable)
                            .context("请选择要另存的 MOD BRF")?;
                        self.out = read(self.src, id)?;
                        self.plan
                            .warnings
                            .insert("另存为独立文件，避免在 module.ini 中重复加载同名资源".into());
                    }
                    Material => self.add_material()?,
                    Dds => self.external_dds()?,
                    Obj => self.obj()?,
                    Smd => self.smd()?,
                    Model => self.import()?,
                    Copy | Full | Duplicate | Cut => self.copy()?,
                    Merge => self.merge()?,
                    _ => unreachable!(),
                }
                self.store_output()?;
            }
        }
        for (id, bank) in &self.edits {
            let a = &self.src.summary.archives[*id];
            self.job.add(
                self.src.root != self.dst.root,
                format!("Resource/{}", a.file),
                Some(a.digest()?),
                Some(bank.bytes()?),
            )?;
        }
        Ok(())
    }
}

pub fn transfer(dst: &Catalog, request: &Request, token: Option<&str>) -> Result<Plan> {
    let external = request
        .source
        .as_ref()
        .filter(|p| p.as_path() != dst.root)
        .map(|p| {
            Catalog::open_project(
                p,
                request.source_game.as_deref().or(dst.game.as_deref()),
                dst.discover_game,
            )
        })
        .transpose()?;
    let src = external.as_ref().unwrap_or(dst);
    let source_stamp = stamp(src)?;
    if let Some(s) = &request.stamp {
        ensure!(*s == source_stamp, "复制后来源已变化，请重新复制")
    }
    let cross = src.root != dst.root;
    if cross
        && !matches!(
            request.op,
            Op::Full | Op::Copy | Op::Cut | Op::Action | Op::Merge | Op::Undo | Op::Redo
        )
    {
        bail!("此操作仅支持当前 MOD")
    }
    let mut w = Work {
        req: request,
        src,
        dst,
        job: Job::new(&dst.root, cross.then_some(&src.root))?,
        plan: Plan {
            source: src.root.clone(),
            target: dst.root.clone(),
            ..Plan::default()
        },
        input: BTreeMap::new(),
        edits: BTreeMap::new(),
        out: Archive::default(),
        new: request.create || matches!(request.op, Op::New | Op::SaveAs),
        archive: String::new(),
        version: None,
        materials: BTreeMap::new(),
        textures: BTreeMap::new(),
        occupied: BTreeSet::new(),
        shaders: BTreeSet::new(),
        previous: model::Trace::default(),
        actions_written: vec![],
        effects: None,
    };
    w.build()?;
    let mut plan = w.plan;
    if w.job
        .changes
        .iter()
        .any(|c| c.path.starts_with("Textures/"))
    {
        let bytes = fs::read(dst.root.join("module.ini"))?;
        let ini = String::from_utf8_lossy(&bytes);
        if !ini
            .lines()
            .filter_map(|l| l.split('#').next()?.split_once('='))
            .any(|(k, v)| k.trim() == "scan_module_textures" && v.trim() == "1")
        {
            plan.warnings.insert(
                "请核对目标 module.ini 的 scan_module_textures 开关，OpenBRF Studio 预览始终扫描本地贴图"
                    .into(),
            );
        }
    }
    plan.files.clone_from(&w.job.changes);
    plan.token = digest(&serde_json::to_vec(&(
        request,
        &plan,
        &w.job.revision,
        source_stamp,
        stamp(dst)?,
    ))?);
    if let Some(t) = token {
        ensure!(t == plan.token, "计划或资源已改变，请重新预览");
        w.job
            .commit(matches!(request.op, Op::Undo | Op::Redo), || {
                let reopened = Catalog::open_explicit(&dst.root, dst.game.as_deref())?;
                if w.new
                    && request.op != Op::SaveAs
                    && plan.files.iter().any(|f| f.path.ends_with(".brf"))
                {
                    ensure!(
                        reopened
                            .summary
                            .archives
                            .iter()
                            .any(|a| a.editable && a.file == request.archive),
                        "注册新 BRF 失败"
                    );
                }
                if cross && plan.files.iter().any(|f| f.source) {
                    Catalog::open_explicit(&src.root, src.game.as_deref())?;
                }
                Ok(())
            })?;
        plan.applied = true;
    }
    Ok(plan)
}
