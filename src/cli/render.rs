/*
 * [INPUT]: view 与 render 子命令、Catalog 与试穿参数
 * [OUTPUT]: 解析同级分件和多网格列表，创建交互预览或出图任务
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
pub struct MeshArgs {
    /// 网格名或 #编号，可重复指定以按原始坐标合看
    #[arg(long)]
    mesh: Vec<String>,
    /// 展开同一 BRF 内、同一 LOD 的数字分件
    #[arg(long, requires = "mesh")]
    group: bool,
    /// 用资源包文件名区分同名网格
    #[arg(long, requires = "mesh")]
    archive: Option<String>,
}

#[derive(Args)]
#[command(group(clap::ArgGroup::new("subject").required(true).args(["troop","item","mesh"])))]
#[command(group(clap::ArgGroup::new("mesh_options")
    .args(["group", "archive", "orientation"])
    .multiple(true)
    .conflicts_with_all(["troop", "item"])))]
pub struct Render {
    #[arg(long)]
    troop: Option<String>,
    #[arg(long)]
    item: Option<String>,
    #[command(flatten)]
    meshes: MeshArgs,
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

impl MeshArgs {
    pub fn resolve(&self, c: &Catalog) -> Result<Vec<usize>> {
        ensure!(!self.mesh.is_empty(), "请用 --mesh 指定要预览的网格");
        let mut selected = vec![];
        let families = if self.group {
            c.mesh_families()
        } else {
            vec![]
        };
        let mut seen = std::collections::HashSet::new();
        for name in &self.mesh {
            let first = query::mesh_id(c, name, self.archive.as_deref())?;
            let group = families
                .iter()
                .flat_map(|f| &f.levels)
                .find(|l| l.parts.iter().any(|&(_, id)| id == first));
            if let Some(level) = group {
                selected.extend(
                    level
                        .parts
                        .iter()
                        .map(|&(_, id)| id)
                        .filter(|i| seen.insert(*i)),
                );
            } else if seen.insert(first) {
                selected.push(first);
            }
        }
        Ok(selected)
    }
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
        let meshes = if !self.meshes.mesh.is_empty() {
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
            self.meshes.resolve(c)?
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
            vec![]
        };
        let job = json!({"meshes":meshes,"plans":plans,"action":self.action,"variant":self.variant,"phase":self.phase,"mode":self.mode,
            "orientation":self.orientation,"angle":self.angle,"mounted":self.mounted,"transparent":self.transparent,
            "width":self.width,"height":self.height});
        Ok(Export {
            job,
            path: self.out,
            as_json,
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::{Args, cli::Action};
    use clap::Parser;

    #[test]
    fn interactive_and_export_commands_accept_multiple_meshes() {
        let mut args = vec![
            "studio", "view", "--mesh", "coat.1", "--mesh", "#23", "--group",
        ];
        let Some(Action::View(view)) = Args::try_parse_from(&args).unwrap().action else {
            panic!("没有识别预览命令");
        };
        assert_eq!(view.mesh, ["coat.1", "#23"]);
        assert!(view.group);
        args[1] = "render";
        args.extend(["--out", "coat.png"]);
        let Some(Action::Render(job)) = Args::try_parse_from(&args).unwrap().action else {
            panic!("没有识别出图命令");
        };
        assert_eq!(job.meshes.mesh, view.mesh);
        assert!(job.meshes.group);
    }

    #[test]
    fn mesh_options_cannot_mix_with_actors() {
        let base = ["studio", "render", "--out", "out.png", "--troop", "1"];
        for extra in [
            vec!["--mesh", "coat"],
            vec!["--group"],
            vec!["--orientation", "side"],
            vec!["--archive", "kit.brf"],
        ] {
            assert!(Args::try_parse_from(base.into_iter().chain(extra)).is_err());
        }
    }
}
