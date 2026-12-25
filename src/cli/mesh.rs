/*
 * [INPUT]: 网格名、编号、BRF 文件名与 Catalog
 * [OUTPUT]: 同级分件选集和不含顶点数组的 inspect 查询结果
 * [POS]: 只读检查、交互预览和 PNG 出图共用的网格定位
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::query;
use anyhow::{Result, ensure};
use clap::Args;
use openbrf_studio::Catalog;
use serde_json::{Value, json};

#[derive(Args)]
pub struct MeshArgs {
    /// 网格名或 #编号，可重复指定以按原始坐标合看
    #[arg(long)]
    pub(super) mesh: Vec<String>,
    /// 展开同一 BRF 内、同一 LOD 的数字分件
    #[arg(long, requires = "mesh")]
    pub(super) group: bool,
    /// 用资源包文件名区分同名网格
    #[arg(long, requires = "mesh")]
    archive: Option<String>,
}

impl MeshArgs {
    pub fn resolve(&self, c: &Catalog) -> Result<Vec<usize>> {
        ensure!(!self.mesh.is_empty(), "请用 --mesh 指定要预览的网格");
        let mut selected = vec![];
        let families = if self.group {
            c.mesh_families()
        } else {
            vec![]
        };
        let mut seen = std::collections::HashSet::new();
        for name in &self.mesh {
            let first = query::mesh_id(c, name, self.archive.as_deref(), self.group)?;
            let group = families
                .iter()
                .flat_map(|f| &f.levels)
                .find(|l| l.parts.iter().any(|&(_, id)| id == first));
            if let Some(level) = group {
                selected.extend(
                    level
                        .parts
                        .iter()
                        .map(|&(_, id)| id)
                        .filter(|i| seen.insert(*i)),
                );
            } else if seen.insert(first) {
                selected.push(first);
            }
        }
        Ok(selected)
    }

    pub fn inspect(&self, catalog: &Catalog) -> Result<Value> {
        let mut rows = Vec::new();
        for index in self.resolve(catalog)? {
            let mut row = json!(catalog.trace(index)?);
            row["index"] = json!(index);
            rows.push(row);
        }
        Ok(Value::Array(rows))
    }
}
