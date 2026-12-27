/*
 * [INPUT]: 来源模组或内容包、选中的物品和兵种
 * [OUTPUT]: 合并计划，新建的内容包或新模组
 * [POS]: 命令行的内容合并、打包和复制模组
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use clap::Args;
use openbrf_studio::{
    Catalog,
    transfer::{Merge as Wanted, Op, Pack as Info, Plan, Request, new_module, new_pack, transfer},
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Args)]
pub struct Merge {
    /// 来源模组，或带 pack.json 的内容包
    #[arg(long)]
    pub(super) from: PathBuf,
    /// 物品的编号、名称或内部 ID，可重复。省略时采用内容包列出的全部内容
    #[arg(long = "item")]
    items: Vec<String>,
    /// 兵种，连同他的装备，可重复
    #[arg(long = "troop")]
    troops: Vec<String>,
    /// 目标已有同名内容时原位替换，不改名
    #[arg(long)]
    replace: bool,
    /// 存放模型的资源包，省略时按来源命名
    #[arg(long)]
    archive: Option<String>,
    /// 预览返回的 token，带上它才会写入
    #[arg(long)]
    pub(super) apply: Option<String>,
}

fn info(folder: &Path) -> Result<Option<Info>> {
    let path = folder.join("pack.json");
    if !path.is_file() {
        return Ok(None);
    }
    let pack: Info = serde_json::from_slice(&std::fs::read(path)?).context("pack.json 格式不对")?;
    ensure!(pack.format == 1, "不认识的内容包版本 {}", pack.format);
    Ok(Some(pack))
}

/// 资源包名只用英文、数字、横线和下划线。
fn slug(text: &str) -> String {
    let keep = |c: char| {
        if c.is_ascii_alphanumeric() || "-_".contains(c) {
            c
        } else {
            '_'
        }
    };
    let name: String = text.chars().map(keep).collect();
    let name = name.trim_matches('_').to_ascii_lowercase();
    if name.is_empty() {
        "merged".into()
    } else {
        name
    }
}

fn request(
    c: &Catalog,
    from: &Path,
    game: Option<&Path>,
    archive: String,
    wanted: Wanted,
) -> Request {
    let known = c.summary.archives.iter();
    let known = known.clone().any(|a| a.editable && a.file == archive);
    Request {
        create: !known,
        archive,
        source: Some(from.to_owned()),
        source_game: game.map(Path::to_owned),
        merge: Some(wanted),
        ..Request::new(Op::Merge)
    }
}

impl Merge {
    pub fn run(&self, c: &Catalog) -> Result<Plan> {
        let pack = info(&self.from)?;
        let name = match &pack {
            Some(pack) => pack.name.clone(),
            None => {
                let folder = self.from.file_name().and_then(|n| n.to_str());
                folder.context("来源路径缺少文件夹名")?.to_owned()
            }
        };
        let (mut items, mut troops) = (self.items.clone(), self.troops.clone());
        if items.is_empty() && troops.is_empty() {
            let pack = pack.context("请用 --item 或 --troop 选择内容")?;
            (items, troops) = (pack.items, pack.troops);
        }
        let archive = self.archive.clone();
        let archive = archive.unwrap_or_else(|| format!("merged_{}.brf", slug(&name)));
        let wanted = Wanted {
            items,
            troops,
            replace: self.replace,
            label: Some(name),
        };
        let request = request(c, &self.from, None, archive, wanted);
        transfer(c, &request, self.apply.as_deref())
    }
}

#[derive(Args)]
pub struct Pack {
    /// 新的内容包文件夹
    #[arg(long)]
    pub(super) out: PathBuf,
    /// 内容包的名称
    #[arg(long)]
    name: String,
    #[arg(long, default_value = "1.0")]
    release: String,
    #[arg(long, default_value = "")]
    author: String,
    /// 许可证，写明别人能不能再分发
    #[arg(long, default_value = "")]
    license: String,
    #[arg(long = "item")]
    items: Vec<String>,
    #[arg(long = "troop")]
    troops: Vec<String>,
}

impl Pack {
    pub fn run(&self, c: &Catalog) -> Result<Value> {
        ensure!(
            !(self.items.is_empty() && self.troops.is_empty()),
            "请用 --item 或 --troop 选择内容"
        );
        ensure!(!self.out.exists(), "{} 已存在", self.out.display());
        let parent = self.out.parent().filter(|p| !p.as_os_str().is_empty());
        let parent = parent.unwrap_or(Path::new("."));
        // 全部完成后才出现在指定位置
        let stage = tempfile::tempdir_in(parent)?;
        let folder = stage.path().join("pack");
        let (root, game) = c.directories();
        let ids = |list: &[String], find: &dyn Fn(&str) -> Result<String>| {
            list.iter().map(|q| find(q)).collect::<Result<Vec<_>>>()
        };
        let pack = Info {
            format: 1,
            name: self.name.clone(),
            version: self.release.clone(),
            author: self.author.clone(),
            license: self.license.clone(),
            items: ids(&self.items, &|q| {
                Ok(c.roster.items[c.roster.item_id(q)?].id.clone())
            })?,
            troops: ids(&self.troops, &|q| {
                Ok(c.roster.troops[c.roster.troop_id(q)?].id.clone())
            })?,
        };
        new_pack(&folder, &pack)?;
        let target = Catalog::open_explicit(&folder, game)?;
        let wanted = Wanted {
            items: pack.items.clone(),
            troops: pack.troops.clone(),
            replace: false,
            label: Some(pack.name.clone()),
        };
        let archive = format!("{}.brf", slug(&pack.name));
        let request = request(&target, root, game, archive, wanted);
        let plan = transfer(&target, &request, None)?;
        let done = transfer(&target, &request, Some(&plan.token))?;
        // 打包过程的撤销记录对使用者没有用
        let history = folder.join("Resource/.openbrf-studio");
        if history.is_dir() {
            std::fs::rename(&history, stage.path().join("history"))?;
        }
        std::fs::rename(&folder, &self.out)?;
        Ok(
            json!({"path": self.out, "pack": pack, "warnings": done.warnings, "mapping": done.mapping}),
        )
    }
}

#[derive(Args)]
pub struct Clone {
    /// 新模组的文件夹，通常与原模组并排放在 Modules 里
    #[arg(long)]
    pub(super) out: PathBuf,
}

impl Clone {
    pub fn run(&self, c: &Catalog) -> Result<Value> {
        let bytes = new_module(c.directories().0, &self.out)?;
        Ok(json!({"path": self.out, "bytes": bytes}))
    }
}
