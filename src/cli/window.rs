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

/// 安装包把命令行和窗口程序放在同一目录。
fn application() -> Result<PathBuf> {
    if let Some(path) = env::var_os("OPENBRF_STUDIO_APP") {
        return Ok(path.into());
    }
    let program = env::current_exe()?.canonicalize()?;
    // nsh 在部分平台上去掉名称中的空格
    ["OpenBRF Studio", "OpenBRFStudio"]
        .map(|name| program.with_file_name(format!("{name}{}", env::consts::EXE_SUFFIX)))
        .into_iter()
        .find(|path| path.is_file())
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
