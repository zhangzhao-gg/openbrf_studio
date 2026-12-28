/*
 * [INPUT]: 外来模型文件、大小与动作参数，或写好的 JSON 设置
 * [OUTPUT]: 与 transfer 相同的计划，附带模型检查结果
 * [POS]: 命令行的外来模型导入
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use clap::Args;
use openbrf_studio::{
    Catalog,
    transfer::{Creature, Import as Settings, Op, Plan, Request, transfer},
};
use std::path::PathBuf;

#[derive(Args)]
pub struct Import {
    /// GLB、glTF、FBX 或 SMD 文件
    file: PathBuf,
    /// 资源名前缀，小写英文、数字和下划线
    #[arg(long)]
    name: String,
    /// 目标资源包，省略时新建 <名称>.brf
    #[arg(long)]
    archive: Option<String>,
    /// JSON 设置文件，可写动作区间、事件和受击范围。下面的参数优先于它
    #[arg(long)]
    settings: Option<PathBuf>,
    /// 初始姿势的高度，单位米
    #[arg(long, conflicts_with = "scale")]
    height: Option<f64>,
    /// 大小倍率
    #[arg(long)]
    scale: Option<f64>,
    /// 绕竖直轴转动的度数
    #[arg(long, allow_hyphen_values = true)]
    turn: Option<f64>,
    /// 动画取样帧率，默认 30
    #[arg(long)]
    fps: Option<f64>,
    /// 只导入指定的动画，可重复
    #[arg(long = "clip")]
    clips: Vec<String>,
    /// 去掉动画里的水平前进
    #[arg(long)]
    in_place: bool,
    /// 骨骼超过上限时，把影响最小的并入父骨骼
    #[arg(long)]
    reduce: bool,
    /// 骨骼上限，默认 64，最多 255。超过 64 根的骨架要在装有 limits 插件的游戏里才能用
    #[arg(long, value_name = "COUNT")]
    max_bones: Option<usize>,
    /// 拆成硬零件，做成一组场景物件，适合坦克、投石机和机关
    #[arg(long, conflicts_with_all = ["race", "mount"])]
    machine: bool,
    /// 登记成新种族
    #[arg(long)]
    race: bool,
    /// 登记成新坐骑，属性复制自这件现有坐骑，例如 itm_saddle_horse
    #[arg(long, value_name = "ITEM")]
    mount: Option<String>,
    /// 坐骑的背高，单位米，骑手按它调整高度。省略时取模型中间的最高点
    #[arg(long, requires = "mount")]
    seat: Option<f32>,
    /// 哪根骨骼是头，头盔挂在这里。省略时按名称猜，三个参数都只用于种族
    #[arg(long, value_name = "BONE")]
    head: Option<String>,
    /// 哪根骨骼是左手
    #[arg(long, value_name = "BONE")]
    left_hand: Option<String>,
    /// 哪根骨骼是右手，武器挂在这里
    #[arg(long, value_name = "BONE")]
    right_hand: Option<String>,
    /// 替换上次用同一名称导入的内容。没有写的参数沿用上次的设置
    #[arg(long)]
    replace: bool,
    /// 使用已有材质，不转换贴图
    #[arg(long)]
    material: Option<String>,
    /// 新材质的着色器，默认 agent_shader
    #[arg(long)]
    shader: Option<String>,
    /// 预览返回的 token，带上它才会写入
    #[arg(long)]
    pub(super) apply: Option<String>,
}

impl Import {
    /// 会读取的文件，供常驻服务核对目录。
    pub fn reads(&self) -> impl Iterator<Item = &PathBuf> {
        std::iter::once(&self.file).chain(&self.settings)
    }

    pub fn run(&self, c: &Catalog) -> Result<Plan> {
        // 重新导入时在上次的设置上改，没有提到的保持原样
        let mut all = c.creatures().into_iter().chain(c.machines());
        let saved = all.find(|x| self.replace && x.name == self.name);
        let mut settings = match (&self.settings, &saved) {
            (Some(path), _) => {
                let text = std::fs::read(path).context("无法读取设置文件")?;
                serde_json::from_slice(&text).context("设置文件格式不对")?
            }
            (None, Some(saved)) => saved.settings.clone(),
            (None, None) => Settings::default(),
        };
        let options = &mut settings.options;
        if self.height.is_some() || self.scale.is_some() {
            (options.height, options.scale) = (self.height, self.scale);
        }
        if let Some(turn) = self.turn {
            options.turn = turn;
        }
        if let Some(fps) = self.fps {
            options.fps = fps;
        }
        if !self.clips.is_empty() {
            options.clips.clone_from(&self.clips);
        }
        options.in_place |= self.in_place;
        options.reduce |= self.reduce;
        if let Some(most) = self.max_bones {
            options.max_bones = most;
        }
        settings.machine |= self.machine;
        settings.race |= self.race;
        settings.replace |= self.replace;
        settings.seat = self.seat.or(settings.seat);
        let grips = &mut settings.grips;
        for (own, wanted) in [
            (&mut grips.head, &self.head),
            (&mut grips.left_hand, &self.left_hand),
            (&mut grips.right_hand, &self.right_hand),
        ] {
            if wanted.is_some() {
                own.clone_from(wanted);
            }
        }
        if self.mount.is_some() {
            settings.mount.clone_from(&self.mount);
        }
        let archive = self.archive.clone();
        let archive = archive.or_else(|| saved.as_ref()?.archive(c));
        let archive = archive.unwrap_or_else(|| format!("{}.brf", self.name));
        let past = |own: &Option<String>, old: fn(&Creature) -> &Option<String>| {
            own.clone()
                .or_else(|| saved.as_ref().and_then(|s| old(s).clone()))
        };
        let known = c
            .summary
            .archives
            .iter()
            .any(|a| a.editable && a.file == archive);
        let request = Request {
            create: !known,
            archive,
            file: Some(self.file.clone()),
            name: Some(self.name.clone()),
            material: past(&self.material, |s| &s.material),
            shader: past(&self.shader, |s| &s.shader),
            import: Some(settings),
            ..Request::new(Op::Model)
        };
        transfer(c, &request, self.apply.as_deref())
    }
}
