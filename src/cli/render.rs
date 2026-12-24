/*
 * [INPUT]: 网格选集、Catalog 与试穿参数
 * [OUTPUT]: 角色、无试穿物品或网格的 PNG 与结构化结果
 * [POS]: Agent 出图命令，不需要窗口和 WebView
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{OutfitArgs, mesh::MeshArgs};
use anyhow::{Result, ensure};
use clap::Args;
use openbrf_studio::{
    Catalog, resources,
    viewport::{Camera, Mode, Offscreen, Orientation, Scene, View},
};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Mutex, PoisonError},
};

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
    /// 指定装备试穿者，none 为无试穿，base 为基础体型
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
    pub(super) out: PathBuf,
}

impl Render {
    fn check(&self) -> Result<()> {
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
        Ok(())
    }

    fn still(&self) -> bool {
        self.action.is_none() && self.variant.is_none() && self.phase == 0. && !self.mounted
    }

    fn scenes(&self, c: &Catalog) -> Result<(Vec<Scene>, Vec<usize>)> {
        if !self.meshes.mesh.is_empty() {
            ensure!(
                self.still()
                    && self.outfit.changes.is_empty()
                    && self.outfit.face == 0
                    && self.outfit.seed == 0
                    && self.outfit.skin.is_none()
                    && self.outfit.hand == "auto",
                "网格出图不能指定动作或装备"
            );
            let ids = self.meshes.resolve(c)?;
            let mut scene = c.mesh_scene(&ids)?;
            scene.orientation = match self.orientation.as_str() {
                "helmet" => Orientation::Helmet,
                "side" => Orientation::Side,
                _ => Orientation::Standard,
            };
            return Ok((vec![scene], ids));
        }
        let selection = self.outfit.selection(
            c,
            self.troop.as_deref(),
            self.item.as_deref(),
            self.wearer.as_deref(),
        )?;
        let scene = c.outfit_scene(&selection, self.mounted)?;
        if !scene.is_actor() {
            ensure!(self.still(), "无试穿不能播放人物动作");
            let ids = c.outfit(&selection)?.parts.iter().map(|p| p.mesh).collect();
            return Ok((vec![scene], ids));
        }
        let mut scenes = vec![scene];
        if let Some(other) = &self.compare {
            let plain = OutfitArgs {
                hand: "auto".into(),
                ..Default::default()
            };
            let selection = plain.selection(c, Some(other), None, None)?;
            scenes.push(c.outfit_scene(&selection, self.mounted)?);
        }
        for scene in &mut scenes {
            scene.act(c, self.action.as_deref(), self.variant, self.phase)?;
        }
        Ok((scenes, vec![]))
    }

    pub fn run(&self, c: &Catalog) -> Result<Value> {
        self.check()?;
        let (scenes, meshes) = self.scenes(c)?;
        let scenes: Vec<&Scene> = scenes.iter().collect();
        let mut camera = Camera::new(self.width as f32 / self.height as f32 / scenes.len() as f32);
        camera.frame(&scenes, self.angle, false);
        if !scenes[0].is_actor() {
            camera.fill(&scenes);
        }
        // 常驻服务连续出图时复用设备与管线
        static GPU: Mutex<Option<Offscreen>> = Mutex::new(None);
        let mut gpu = GPU.lock().unwrap_or_else(PoisonError::into_inner);
        let gpu = match &mut *gpu {
            Some(gpu) => gpu,
            empty => empty.insert(Offscreen::new()?),
        };
        let pixels = gpu.render(
            self.width,
            self.height,
            &View {
                scenes: &scenes,
                camera,
                mode: match self.mode.as_str() {
                    "wire" => Mode::Wire,
                    "clay" => Mode::Clay,
                    _ => Mode::Map,
                },
                grid: false,
                axes: false,
                background: if self.transparent {
                    [0.; 4]
                } else {
                    [0x29, 0x32, 0x3e, 0xff].map(|v| f64::from(v) / 255.)
                },
            },
        )?;
        resources::new_png(&self.out, |f| {
            let mut encoder = png::Encoder::new(f, self.width, self.height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.set_compression(png::Compression::Fast);
            Ok(encoder.write_header()?.write_image_data(&pixels)?)
        })?;
        let mut warnings: Vec<&String> = scenes.iter().flat_map(|s| &s.warnings).collect();
        warnings.sort_unstable();
        warnings.dedup();
        Ok(
            json!({"path":self.out,"width":self.width,"height":self.height,
            "meshes":meshes,"warnings":warnings}),
        )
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
        let Some(Action::View { meshes: view, .. }) = Args::try_parse_from(&args).unwrap().action
        else {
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
