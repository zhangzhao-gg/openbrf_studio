/*
 * [INPUT]: render 子命令、Catalog 与试穿参数
 * [OUTPUT]: 供桌面渲染器使用的一次性任务
 * [POS]: Agent 出图请求的校验层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{OutfitArgs, query};
use crate::desktop::Export;
use anyhow::{Result, ensure};
use clap::Args;
use openbrf_studio::Catalog;
use serde_json::json;
use std::path::PathBuf;

#[derive(Args)]
#[command(group(clap::ArgGroup::new("subject").required(true).args(["troop","item","mesh"])))]
pub struct Render {
    #[arg(long)]
    troop: Option<String>,
    #[arg(long)]
    item: Option<String>,
    #[arg(long)]
    mesh: Option<String>,
    #[arg(long, requires = "mesh")]
    archive: Option<String>,
    /// 指定装备试穿者
    #[arg(long, requires = "item")]
    wearer: Option<String>,
    /// 并排显示另一名兵种，保持相同缩放
    #[arg(long, requires = "troop")]
    compare: Option<String>,
    #[command(flatten)]
    outfit: OutfitArgs,
    /// actions.txt 中的动作名，bind 显示绑定姿势
    #[arg(long)]
    action: Option<String>,
    /// 不指定时自动选第一段与骨架匹配的动作
    #[arg(long)]
    variant: Option<usize>,
    /// 在动作段中的归一化进度
    #[arg(long, default_value_t = 0.)]
    phase: f32,
    #[arg(long, default_value_t = 0., allow_hyphen_values = true)]
    angle: f32,
    #[arg(long,default_value="standard",value_parser=["standard","helmet","side"],requires="mesh")]
    orientation: String,
    #[arg(long,default_value="map",value_parser=["map","wire","clay"])]
    mode: String,
    #[arg(long)]
    mounted: bool,
    #[arg(long)]
    transparent: bool,
    #[arg(long, default_value_t = 960)]
    width: u32,
    #[arg(long, default_value_t = 1080)]
    height: u32,
    /// 新 PNG 文件，拒绝覆盖已有文件
    #[arg(long)]
    out: PathBuf,
}

impl Render {
    pub fn prepare(self, c: &Catalog, as_json: bool) -> Result<Export> {
        ensure!(
            (0.0..=1.0).contains(&self.phase) && self.angle.is_finite(),
            "进度需在 0 到 1 之间，角度必须有限"
        );
        ensure!(
            (128..=4096).contains(&self.width) && (128..=4096).contains(&self.height),
            "输出边长应为 128 到 4096"
        );
        ensure!(
            self.out
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("png")),
            "输出必须使用 .png 扩展名"
        );
        ensure!(!self.out.try_exists()?, "输出文件已经存在");
        ensure!(
            self.action.as_deref() != Some("bind") || self.variant.is_none(),
            "绑定姿势没有动作变体"
        );
        let mut plans = vec![];
        let mesh = if let Some(name) = self.mesh {
            ensure!(
                self.action.is_none()
                    && self.variant.is_none()
                    && self.phase == 0.
                    && !self.mounted
                    && self.outfit.changes.is_empty()
                    && self.outfit.face == 0
                    && self.outfit.seed == 0
                    && self.outfit.skin.is_none()
                    && self.outfit.hand == "auto",
                "网格出图不能指定动作或装备"
            );
            Some(query::mesh_id(c, &name, self.archive.as_deref())?)
        } else {
            let s = self.outfit.selection(
                c,
                self.troop.as_deref(),
                self.item.as_deref(),
                self.wearer.as_deref(),
            )?;
            plans.push(c.preview(&s)?);
            if let Some(other) = self.compare {
                plans.push(
                    c.preview(
                        &OutfitArgs {
                            hand: "auto".into(),
                            ..Default::default()
                        }
                        .selection(c, Some(&other), None, None)?,
                    )?,
                );
            }
            if self.mounted {
                ensure!(
                    plans
                        .iter()
                        .all(|p| !p["outfit"]["worn"]["horse"].is_null()),
                    "骑乘需要为每个兵种配备坐骑"
                );
            }
            None
        };
        let job = json!({"mesh":mesh,"plans":plans,"action":self.action,"variant":self.variant,"phase":self.phase,"mode":self.mode,
            "orientation":self.orientation,"angle":self.angle,"mounted":self.mounted,"transparent":self.transparent,
            "width":self.width,"height":self.height});
        Ok(Export {
            job,
            path: self.out,
            as_json,
        })
    }
}
