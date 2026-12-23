/*
 * [INPUT]: 命令行参数和 Catalog
 * [OUTPUT]: 桌面会话或查询结果
 * [POS]: 二进制程序入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use openbrf_studio::Catalog;
use std::path::PathBuf;
#[cfg(feature = "desktop")]
mod desktop;

#[derive(Parser)]
#[command(version, about = "OpenBRF Studio · 战团资源浏览器")]
struct Args {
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
#[derive(Subcommand)]
enum Action {
    /// 统计已解析资源及缺失声明
    Scan,
    /// 按网格名列出全部同名定义、材质与贴图候选
    Trace { mesh: String },
}

fn run(args: Args) -> Result<()> {
    let Some(action) = args.action else {
        #[cfg(feature = "desktop")]
        return desktop::launch(args.module, args.game);
        #[cfg(not(feature = "desktop"))]
        anyhow::bail!("请选择 scan 或 trace");
    };
    let cat = Catalog::open(
        args.module.as_deref().context("需要 --module 目录")?,
        args.game.as_deref(),
    )?;
    match action {
        Action::Scan if args.json => println!("{}", serde_json::to_string(&cat.summary)?),
        Action::Scan => {
            let s = &cat.summary;
            println!(
                "{} · {} BRF · {} 网格 · {} 材质 · {} 贴图定义 · {} 缺包",
                s.module,
                s.archives.len(),
                s.mesh_count,
                s.material_count,
                s.texture_count,
                s.missing.len()
            );
            for m in &s.missing {
                println!("? {m}");
            }
        }
        Action::Trace { mesh } => {
            let traces = cat.lookup(&mesh)?;
            if args.json {
                println!("{}", serde_json::to_string(&traces)?);
                return Ok(());
            }
            for t in traces {
                println!("{} / {} → {}", t.source.file, t.mesh.name, t.mesh.material);
                for m in t.materials {
                    println!("  {} · {}", m.source.file, m.shader);
                    for map in m.maps {
                        println!(
                            "    {} → {}",
                            map.slot,
                            map.file.as_deref().unwrap_or("未匹配")
                        );
                    }
                }
            }
        }
    }
    Ok(())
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
