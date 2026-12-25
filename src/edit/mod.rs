/*
 * [INPUT]: 已打开的 Catalog、修改请求与可选的确认令牌
 * [OUTPUT]: 可用资源、可审查的计划或经过校验的本地 BRF 变更
 * [POS]: 桌面与 CLI 共用的编辑入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod patch;
pub use patch::Impact;
pub(crate) mod store;

use crate::{Catalog, Source, brf};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use store::{Revision, Store};

pub(crate) fn digest(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in Sha256::digest(bytes) {
        write!(&mut out, "{b:02x}").unwrap();
    }
    out
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Request {
    pub archive: String,
    #[serde(flatten)]
    pub change: Change,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum Change {
    Assign {
        mesh: String,
        to: String,
    },
    Retexture {
        material: String,
        slot: String,
        to: String,
    },
    Transform {
        mesh: String,
        scale: f32,
        offset: [f32; 3],
        rotate: [f32; 3],
    },
    Revert,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Difference {
    pub target: String,
    pub field: String,
    pub before: String,
    pub after: String,
}

#[derive(Serialize, PartialEq, Debug)]
pub struct Plan {
    pub archive: String,
    pub difference: Difference,
    pub before_hash: String,
    pub after_hash: String,
    pub backup: String,
    pub token: String,
    pub applied: bool,
    pub impact: Impact,
}

impl Catalog {
    pub fn edit_options(&self, mesh: usize) -> Result<serde_json::Value> {
        let source = self.meshes.get(mesh).context("无此网格")?.source;
        let dir = self.summary.archives[source]
            .path
            .parent()
            .context("网格来源无效")?;
        let names = self
            .materials()
            .map(|m| m.record.name.as_str())
            .collect::<std::collections::BTreeSet<_>>();
        let mut textures = self.textures.names(dir);
        textures.extend(
            self.images
                .iter()
                .filter(|i| !i.frames.is_empty() && i.frames.iter().all(Option::is_some))
                .map(|i| i.name.as_str()),
        );
        textures.sort_unstable();
        textures.dedup();
        Ok(serde_json::json!({"materials":names,"textures":textures}))
    }
    fn editable(&self, name: &str) -> Result<(usize, &Source)> {
        let mut matches = self
            .summary
            .archives
            .iter()
            .enumerate()
            .filter(|(_, a)| a.editable && a.file.eq_ignore_ascii_case(name));
        let hit = matches
            .next()
            .context("只能修改 MOD 的 Resource 目录中已加载的 BRF")?;
        ensure!(matches.next().is_none(), "BRF 文件名不唯一");
        Ok(hit)
    }

    /// 不带令牌始终只计算计划。只有计划与调用者核对过的内容相同才替换文件。
    pub fn edit(&self, request: &Request, token: Option<&str>) -> Result<Plan> {
        let (id, source) = self.editable(&request.archive)?;
        let store = Store::open(&self.root, source)?;
        let mut bytes = store.read()?;
        let before_hash = digest(&bytes);
        ensure!(source.digest()? == before_hash, "文件已被修改，请重新扫描");
        let revert = matches!(request.change, Change::Revert);
        let diff = if revert {
            let (original, mut diff) = store.previous(&before_hash)?;
            bytes = original;
            std::mem::swap(&mut diff.before, &mut diff.after);
            diff
        } else {
            self.patch(id, &request.change, &mut bytes)?
        };
        let after_hash = digest(&bytes);
        ensure!(before_hash != after_hash, "该修改不会改变文件");
        brf::parse(&bytes).context("修改后 BRF 复查失败")?;
        let impact = self.impact(id, &diff);
        let backup = store.relative_backup(if revert { &after_hash } else { &before_hash });
        let mut plan = Plan {
            archive: source.file.clone(),
            difference: diff,
            before_hash,
            after_hash,
            backup,
            impact,
            token: String::new(),
            applied: false,
        };
        plan.token = digest(&serde_json::to_vec(&(&self.root, request, &plan))?);
        if let Some(confirmed) = token {
            ensure!(confirmed == plan.token, "确认令牌不匹配，请重新预览修改");
            let step = Revision::from(&plan);
            store.commit(step, revert, &bytes)?;
            plan.applied = true;
        }
        Ok(plan)
    }
}
