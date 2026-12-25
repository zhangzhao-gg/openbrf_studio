/*
 * [INPUT]: 命令行参数、通用 SKILL.md 和 Catalog
 * [OUTPUT]: 版本检查与确认更新、可复制 Skill、初始网格、兵种或装备选集、资源查询、渲染和编辑结果
 * [POS]: 二进制程序入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use clap::Parser;
mod cli;
use cli::Action;
use openbrf_studio::Catalog;
use std::path::PathBuf;
#[cfg(feature = "desktop")]
mod desktop;
mod update;

const SKILL: &str = include_str!("../skills/openbrf-studio/SKILL.md");

#[derive(Parser)]
#[command(version, about = "OpenBRF Studio · 战团资源浏览器")]
struct Args {
    /// 输出通用 SKILL.md，省略本地路径和选择
    #[arg(long, exclusive = true)]
    skill: bool,
    /// 含 module.ini 的 MOD 目录
    #[arg(long, global = true)]
    module: Option<PathBuf>,
    /// 含 CommonRes 的游戏目录
    #[arg(long, global = true)]
    game: Option<PathBuf>,
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    action: Option<Action>,
}
fn run(args: Args) -> Result<()> {
    if args.skill {
        print!("{SKILL}");
        return Ok(());
    }
    let Some(action) = args.action else {
        #[cfg(feature = "desktop")]
        return desktop::launch(args.module, args.game, None);
        #[cfg(not(feature = "desktop"))]
        anyhow::bail!("请指定命令，使用 --help 查看列表");
    };
    if let Action::Update(command) = &action {
        println!("{}", update::run(command)?);
        return Ok(());
    }
    let cat = Catalog::open(
        args.module.as_deref().context("需要 --module 目录")?,
        args.game.as_deref(),
    )?;
    #[cfg(feature = "desktop")]
    {
        let task = match action {
            Action::Render(render) => desktop::Task::Export(render.prepare(&cat, args.json)?),
            Action::View {
                meshes,
                troop,
                item,
            } => {
                let actor = match (troop, item) {
                    (Some(t), _) => {
                        Some(serde_json::json!({"page":"troop","id":cat.roster.troop_id(&t)?}))
                    }
                    (_, Some(i)) => {
                        Some(serde_json::json!({"page":"item","id":cat.roster.item_id(&i)?}))
                    }
                    _ => None,
                };
                let ids = if actor.is_none() {
                    meshes.resolve(&cat)?
                } else {
                    vec![]
                };
                desktop::Task::View(ids, actor)
            }
            other => return other.run(&cat, args.json),
        };
        desktop::launch(args.module, args.game, Some((cat, task)))
    }
    #[cfg(not(feature = "desktop"))]
    action.run(&cat, args.json)
}
fn main() {
    let args = Args::parse();
    let json = args.json;
    if let Err(e) = run(args) {
        if json {
            eprintln!("{}", serde_json::json!({"error":format!("{e:#}")}));
        } else {
            eprintln!("{e:#}");
        }
        std::process::exit(1);
    }
}
