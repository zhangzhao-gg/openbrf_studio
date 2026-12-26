/*
 * [INPUT]: 网格选择或动画名、形变帧和骨架名
 * [OUTPUT]: 新的 SMD 文件和使用的骨架
 * [POS]: 命令行的 SMD 导出，导入走 transfer
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::mesh::MeshArgs;
use anyhow::{Context, Result, bail};
use clap::Args;
use openbrf_studio::{Catalog, resources::new_file};
use serde_json::{Value, json};
use std::{io::Write, path::PathBuf};

#[derive(Args)]
pub struct Smd {
    #[command(flatten)]
    meshes: MeshArgs,
    /// 动画名或 #编号，代替 --mesh
    #[arg(long, conflicts_with = "mesh", required_unless_present = "mesh")]
    animation: Option<String>,
    /// 形变帧序号，0 为基础网格
    #[arg(long, default_value_t = 0, conflicts_with = "animation")]
    frame: u32,
    /// 骨架名。省略时按骨骼数量选择，人物骨架优先
    #[arg(long)]
    skeleton: Option<String>,
    /// 新的 .smd 文件
    #[arg(long)]
    pub(super) out: PathBuf,
}

fn animation(c: &Catalog, name: &str) -> Result<usize> {
    if let Some(id) = name.strip_prefix('#') {
        return id.parse().context("无效动画编号");
    }
    let all = c.animations.iter().enumerate();
    let hits: Vec<_> = all
        .filter(|(_, a)| a.record.name.eq_ignore_ascii_case(name))
        .map(|(i, _)| i)
        .collect();
    match hits[..] {
        [id] => Ok(id),
        [] => bail!("找不到动画 {name}"),
        _ => bail!("动画 {name} 重名，请使用编号，如 #{}", hits[0]),
    }
}

impl Smd {
    pub fn run(&self, c: &Catalog) -> Result<Value> {
        let skeleton = self.skeleton.as_deref();
        let (text, used) = match &self.animation {
            Some(name) => {
                let (text, used) = c.motion_smd(animation(c, name)?, skeleton)?;
                (text, Some(used))
            }
            None => c.smd(&self.meshes.resolve(c)?, self.frame, skeleton)?,
        };
        new_file(
            &self.out,
            "smd",
            |file| Ok(file.write_all(text.as_bytes())?),
        )?;
        Ok(json!({"path": self.out, "skeleton": used}))
    }
}
