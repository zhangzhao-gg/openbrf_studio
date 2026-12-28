/*
 * [INPUT]: 命令行参数、通用 SKILL.md 和 Catalog
 * [OUTPUT]: 独立更新、MCP 常驻查询、可复制 Skill、初始网格、兵种或装备选集、资源查询、渲染和编辑结果
 * [POS]: 二进制程序入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use clap::Parser;
mod cli;
use cli::Action;
use openbrf_studio::{Catalog, SKILL};
use std::path::PathBuf;
mod update;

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
        return open_window(args.module, args.game, None);
        #[cfg(not(feature = "desktop"))]
        anyhow::bail!("请指定命令，使用 --help 查看列表");
    };
    if let Action::Update(command) = &action {
        println!("{}", update::run(command)?);
        return Ok(());
    }
    if let Action::Serve { allow } = &action {
        let _update_guard = update::lock(false)?;
        return cli::serve::serve(
            args.module,
            args.game,
            allow,
            std::io::stdin().lock(),
            std::io::stdout().lock(),
        );
    }
    let cat = Catalog::open(
        args.module.as_deref().context("需要 --module 目录")?,
        args.game.as_deref(),
    )?;
    let Action::View {
        meshes,
        troop,
        item,
    } = action
    else {
        return action.run(&cat, args.json);
    };
    let view = match (troop, item) {
        (Some(t), _) => serde_json::json!({"page":"troop","id":cat.roster.troop_id(&t)?}),
        (_, Some(i)) => serde_json::json!({"page":"item","id":cat.roster.item_id(&i)?}),
        _ => serde_json::json!({"page":"mesh","ids":meshes.resolve(&cat)?}),
    };
    #[cfg(feature = "desktop")]
    return open_window(args.module, args.game, Some(view));
    #[cfg(not(feature = "desktop"))]
    anyhow::bail!("此构建不含窗口，无法显示 {view}，请使用 render 导出 PNG")
}
/// 窗口打开期间持有更新锁，避免程序被替换。新版提示由窗口显示。
#[cfg(feature = "desktop")]
fn open_window(
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    view: Option<serde_json::Value>,
) -> Result<()> {
    let _update_guard = update::desktop(true)?;
    let check = std::env::var_os("OPENBRF_NO_UPDATE_CHECK").is_none();
    openbrf_studio::window::launch(openbrf_studio::window::Start {
        module,
        game,
        view,
        update: check.then_some(|| update::run(&update::Update::Check)),
    })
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
