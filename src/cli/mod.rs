/*
 * [INPUT]: clap 参数与统一的 Catalog
 * [OUTPUT]: 独立更新命令、MCP 服务、网格检查、交互预览、出图、查询、试穿、资源迁移与编辑计划
 * [POS]: CLI 命令分发层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod edit;
mod import;
mod merge;
mod mesh;
mod query;
#[cfg(feature = "render")]
mod render;
pub mod serve;
mod smd;

use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use openbrf_studio::{Catalog, resources, warband::Selection};
use serde_json::{Value, json};

#[derive(Args, Debug, Default)]
pub struct OutfitArgs {
    /// 可重复使用，比如 --set head=23 --set horse=none
    #[arg(long = "set", value_name = "SLOT=ITEM")]
    pub changes: Vec<String>,
    /// 0 使用各槽第一件，其他数值生成可重复的预览
    #[arg(long, default_value_t = 0)]
    pub seed: u32,
    /// 采用第一组或第二组兵种面部参数
    #[arg(long,default_value_t=0,value_parser=clap::value_parser!(u8).range(0..=1))]
    pub face: u8,
    /// 手持状态
    #[arg(long,default_value="auto",value_parser=["auto","melee","ranged","none"])]
    pub hand: String,
    /// 可选的皮肤编号
    #[arg(long)]
    pub skin: Option<usize>,
}
impl OutfitArgs {
    pub fn selection(
        &self,
        c: &Catalog,
        troop: Option<&str>,
        item: Option<&str>,
        wearer: Option<&str>,
    ) -> Result<Selection> {
        let r = &c.roster;
        let mut out = Selection {
            troop: troop.map(|q| r.troop_id(q)).transpose()?,
            item: item.map(|q| r.item_id(q)).transpose()?,
            bare: wearer.map(|s| s == "none"),
            wearer: wearer
                .filter(|s| !matches!(*s, "none" | "base"))
                .map(|q| r.troop_id(q))
                .transpose()?,
            seed: self.seed,
            face: self.face,
            hand: self.hand.clone(),
            skin: self.skin,
            ..Default::default()
        };
        for change in &self.changes {
            let (slot, id) = change.split_once('=').context("--set 需要 SLOT=ITEM")?;
            let value = if id == "none" {
                None
            } else {
                Some(r.item_id(id)?)
            };
            ensure!(
                out.overrides.insert(slot.to_owned(), value).is_none(),
                "重复的装备槽 {slot}"
            );
        }
        Ok(out)
    }
}

#[derive(Subcommand)]
pub enum Action {
    /// 不打开 MOD，检查版本或安装用户确认过的更新
    #[command(subcommand)]
    Update(crate::update::Update),
    /// 在交互窗口打开网格、兵种或物品
    View {
        #[command(flatten)]
        meshes: mesh::MeshArgs,
        #[arg(long,conflicts_with_all=["mesh","archive","item"])]
        troop: Option<String>,
        #[arg(long,conflicts_with_all=["mesh","archive"])]
        item: Option<String>,
    },
    /// 查询一组指定网格的来源、材质候选和贴图，不展开几何数组
    Inspect(mesh::MeshArgs),
    /// 将兵种、物品或网格渲染为 PNG，不需要打开窗口
    #[cfg(feature = "render")]
    Render(Box<render::Render>),
    /// 预览修改或按确认令牌写回带备份的 MOD 资源包
    Edit(edit::Edit),
    /// 资源与动作迁移的 JSON 请求。默认只预览，--apply 携带刚返回的 token
    Transfer {
        #[arg(long)]
        request: String,
        #[arg(long)]
        apply: Option<String>,
    },
    /// 导入带骨骼动画的 GLB、glTF、FBX 或 SMD，新建骨架、模型、动作和受击范围。默认只预览
    Import(Box<import::Import>),
    /// 把物品和兵种连同定义、模型和贴图合并进当前模组。默认只预览
    Merge(merge::Merge),
    /// 把选中的物品和兵种做成可以分享的内容包
    Pack(merge::Pack),
    /// 复制出一个新模组，在新模组里合并，原模组不动
    Clone(merge::Clone),
    /// 在标准输入输出上提供 MCP 服务，供 Agent 连续调用
    Serve {
        /// 除 --module 外允许操作的目录（本体只读），可重复
        #[arg(long)]
        allow: Vec<std::path::PathBuf>,
    },
    /// 统计定义与缺失包
    Scan,
    /// 按网格全名追踪材质和贴图
    Trace { mesh: String },
    /// 列出资源，按名称、编号或内部 ID 过滤
    List {
        kind: query::Kind,
        #[arg(default_value = "")]
        query: String,
    },
    /// 按编号、名称或内部 ID 组合兵种
    Troop {
        troop: String,
        #[command(flatten)]
        outfit: OutfitArgs,
    },
    /// 查看物品，可指定试穿兵种
    Item {
        item: String,
        #[arg(long)]
        wearer: Option<String>,
        #[command(flatten)]
        outfit: OutfitArgs,
    },
    /// 反查可能受影响的网格、物品和兵种
    Uses {
        kind: resources::Reference,
        name: String,
    },
    /// 检查模型、装备和贴图，--deep 额外解码基础网格与骨骼动画，校验贴图格式、尺寸和首层长度
    Check {
        #[arg(long)]
        deep: bool,
    },
    /// 查看原始纹理元数据，可按原始分辨率导出 PNG
    Texture {
        name: String,
        /// 多帧贴图选择帧号，从 0 开始
        #[arg(long, default_value_t = 0)]
        frame: usize,
        #[arg(long)]
        out: Option<std::path::PathBuf>,
    },
    /// 将带骨骼权重的模型或骨骼动画导出为 SMD，供 Blender 和 3ds Max 编辑
    Smd(smd::Smd),
    /// 导出单个网格的原始几何、材质和蒙皮信息到标准输出
    Geometry {
        mesh: String,
        #[arg(long)]
        archive: Option<String>,
        /// 形变帧序号，0 为基础网格，1 为首个额外形变帧
        #[arg(long, default_value_t = 0)]
        frame: u32,
    },
}

impl Action {
    pub fn query(&self, c: &Catalog) -> Result<Value> {
        Ok(match self {
            Self::Update(_) => anyhow::bail!("请在终端单独运行更新命令"),
            Self::View { .. } => anyhow::bail!("view 会打开窗口，请直接在终端运行"),
            #[cfg(feature = "render")]
            Self::Render(render) => render.run(c)?,
            Self::Serve { .. } => anyhow::bail!("已在服务中"),
            Self::Inspect(meshes) => meshes.inspect(c)?,
            Self::Transfer { request, apply } => json!(openbrf_studio::transfer::transfer(
                c,
                &serde_json::from_str(request)?,
                apply.as_deref()
            )?),
            Self::Edit(edit) => json!(edit.run(c)?),
            Self::Import(import) => json!(import.run(c)?),
            Self::Merge(merge) => json!(merge.run(c)?),
            Self::Pack(pack) => pack.run(c)?,
            Self::Clone(clone) => clone.run(c)?,
            Self::Smd(smd) => smd.run(c)?,
            Self::Scan => json!(c.summary),
            Self::Trace { mesh } => json!(c.lookup(mesh)?),
            Self::List { kind, query } => json!(query::list(c, *kind, query)),
            Self::Troop { troop, outfit } => {
                c.preview(&outfit.selection(c, Some(troop), None, None)?)?
            }
            Self::Item {
                item,
                wearer,
                outfit,
            } => c.preview(&outfit.selection(c, None, Some(item), wearer.as_deref())?)?,
            Self::Uses { kind, name } => resources::users(c, *kind, name)?,
            Self::Check { deep } => resources::check(c, *deep)?,
            Self::Texture { name, frame, out } => {
                let id = c.image_id(name)?;
                let selected = c.image_frame(id, *frame)?;
                let meta = c.image_info(selected, out.as_deref())?;
                json!({"index":id,"frame":frame,"frame_count":c.images[id].frames.len().max(1),
                    "selected_index":selected,"image":c.images[selected],"info":meta,"path":out})
            }
            Self::Geometry {
                mesh,
                archive,
                frame,
            } => {
                let id = query::mesh_id(c, mesh, archive.as_deref(), false)?;
                json!({"trace":c.trace(id)?,"geometry":c.frame(id,*frame)?})
            }
        })
    }
    pub fn run(self, c: &Catalog, as_json: bool) -> Result<()> {
        if as_json {
            println!("{}", self.query(c)?);
            return Ok(());
        }
        match &self {
            Self::Scan => {
                let s = &c.summary;
                println!(
                    "{} · {} BRF · {} 网格 · {} 材质 · {} 贴图定义 · {} 物品 · {} 兵种 · {} 缺包",
                    s.module,
                    s.archives.len(),
                    s.mesh_count,
                    s.material_count,
                    s.texture_count,
                    s.item_count,
                    s.troop_count,
                    s.missing.len()
                );
                for m in s.missing.iter().chain(&s.warnings) {
                    println!("? {m}");
                }
            }
            Self::Trace { mesh } => {
                for t in c.lookup(mesh)? {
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
            Self::List { kind, query } => {
                for row in query::list(c, *kind, query) {
                    println!(
                        "#{}  {}  {}",
                        row["index"],
                        row["name"].as_str().unwrap_or(""),
                        row["id"].as_str().or(row["source"].as_str()).unwrap_or("")
                    );
                }
            }
            Self::Item { .. } | Self::Troop { .. } => {
                let plan = self.query(c)?;
                if let Some(t) = plan["troop"]["name"].as_str() {
                    println!("{t}  Lv.{}", plan["troop"]["level"]);
                }
                for (slot, it) in plan["equipment"].as_object().context("缺少装备表")? {
                    println!(
                        "  {slot:<8}  #{}  {}  {}",
                        it["index"],
                        it["name"].as_str().unwrap_or(""),
                        it["id"].as_str().unwrap_or("")
                    );
                }
                for warning in plan["outfit"]["warnings"].as_array().into_iter().flatten() {
                    println!("? {warning}");
                }
            }
            #[cfg(feature = "render")]
            Self::Render(render) => {
                let result = render.run(c)?;
                println!("已导出 {}", render.out.display());
                for warning in result["warnings"].as_array().into_iter().flatten() {
                    eprintln!("? {}", warning.as_str().unwrap_or_default());
                }
            }
            _ => println!("{}", serde_json::to_string_pretty(&self.query(c)?)?),
        }
        Ok(())
    }
}
