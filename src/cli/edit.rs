/*
 * [INPUT]: edit 的参数和确认令牌
 * [OUTPUT]: 可复用的编辑计划与实际写入结果
 * [POS]: 连接 CLI 与受控的编辑入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::Result;
use clap::{Args, Subcommand};
use openbrf_studio::{
    Catalog,
    edit::{Change, Plan, Request},
};

#[derive(Args)]
pub struct Edit {
    /// MOD 的 Resource 目录内已加载的 BRF 文件名，含扩展名
    #[arg(long)]
    archive: String,
    /// 省略时只预览，确认后传入上次返回的 token
    #[arg(long, global = true)]
    pub(super) apply: Option<String>,
    #[command(subcommand)]
    op: Operation,
}

fn xyz(value: &str) -> Result<[f32; 3], String> {
    let parts = value
        .split(',')
        .map(|v| v.trim().parse::<f32>())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| "请输入逗号分隔的三个数值")?;
    parts.try_into().map_err(|_| "需要 X,Y,Z 三个数值".into())
}

#[derive(Subcommand, Clone)]
enum Operation {
    /// 设置网格材质
    Assign {
        #[arg(long)]
        mesh: String,
        #[arg(long)]
        to: String,
    },
    /// 设置材质贴图通道，none 表示清空
    Retexture {
        #[arg(long)]
        material: String,
        #[arg(long,value_parser=["diffuse","diffuse2","normal","environment","specular"])]
        slot: String,
        #[arg(long)]
        to: String,
    },
    /// 绕文件原点依次等比缩放、旋转、平移，包含形变帧
    Transform {
        #[arg(long)]
        mesh: String,
        #[arg(long, default_value_t = 1.)]
        scale: f32,
        /// 文件坐标中的位移 X,Y,Z
        #[arg(long,value_parser=xyz,allow_hyphen_values=true,default_value="0,0,0")]
        offset: [f32; 3],
        /// 绕 X、Y、Z 轴的角度，单位为度
        #[arg(long,value_parser=xyz,allow_hyphen_values=true,default_value="0,0,0")]
        rotate: [f32; 3],
    },
    /// 仅当文件与上次写入完全一致时，回退一次
    Revert,
}

impl Edit {
    pub fn run(&self, c: &Catalog) -> Result<Plan> {
        let change = match self.op.clone() {
            Operation::Assign { mesh, to } => Change::Assign { mesh, to },
            Operation::Retexture { material, slot, to } => Change::Retexture { material, slot, to },
            Operation::Transform {
                mesh,
                scale,
                offset,
                rotate,
            } => Change::Transform {
                mesh,
                scale,
                offset,
                rotate,
            },
            Operation::Revert => Change::Revert,
        };
        c.edit(
            &Request {
                archive: self.archive.clone(),
                change,
            },
            self.apply.as_deref(),
        )
    }
}
