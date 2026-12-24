/*
 * [INPUT]: 已解析的网格、兵种或物品编号
 * [OUTPUT]: 定位到该选择的 nsh 窗口进程
 * [POS]: 不含桌面窗口的命令行构建用它执行 view
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result};
use openbrf_studio::Catalog;
use serde_json::{Value, json};
use std::{
    env,
    path::PathBuf,
    process::{Command, Stdio},
};

/// 安装包把命令行放在 `nsh/assets/bin/<系统>/`，窗口程序在包内的固定位置。
fn application() -> Result<PathBuf> {
    if let Some(path) = env::var_os("OPENBRF_STUDIO_APP") {
        return Ok(path.into());
    }
    let program = env::current_exe()?.canonicalize()?;
    let name = format!("OpenBRF Studio{}", env::consts::EXE_SUFFIX);
    program
        .ancestors()
        .nth(4)
        .filter(|nsh| nsh.ends_with("nsh") && program.starts_with(nsh.join("assets/bin")))
        .and_then(|nsh| {
            let root = nsh.parent()?;
            Some(if cfg!(target_os = "macos") {
                root.parent()?.join("MacOS").join(name)
            } else {
                root.join(name)
            })
        })
        .filter(|path| path.is_file())
        .context("找不到 OpenBRF Studio 窗口程序，请用 OPENBRF_STUDIO_APP 指定可执行文件")
}

pub fn open(c: &Catalog, meshes: &[usize], actor: Option<Value>) -> Result<()> {
    let (module, game) = c.directories();
    let view = actor.unwrap_or_else(|| json!({"page": "mesh", "ids": meshes}));
    let mut command = Command::new(application()?);
    command
        .env("OPENBRF_STUDIO_MODULE", module)
        .env("OPENBRF_STUDIO_VIEW", view.to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(game) = game {
        command.env("OPENBRF_STUDIO_GAME", game);
    }
    command.spawn().context("无法打开窗口")?;
    Ok(())
}
