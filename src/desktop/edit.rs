/*
 * [INPUT]: 当前桌面会话、网格 ID 或编辑请求
 * [OUTPUT]: 可用名称、材质预览、修改计划和写入结果
 * [POS]: 桌面和共享编辑入口之间的边界
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Export, Reply, Shared, current};
use openbrf_studio::{
    Catalog,
    edit::{Plan, Request},
};
use serde_json::{Value, json};
use tauri::State;

#[tauri::command]
pub(super) fn edit_options(id: usize, state: State<'_, Shared>) -> Reply<Value> {
    current(&state)?.edit_options(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) fn material_preview(id: usize, name: String, state: State<'_, Shared>) -> Reply<Value> {
    let c = current(&state)?;
    let entry = c.meshes.get(id).ok_or("无此网格")?;
    Ok(json!(c.candidates(entry.source, &name)))
}

#[tauri::command]
pub(super) async fn edit_plan(
    request: Request,
    token: Option<String>,
    state: State<'_, Shared>,
    job: State<'_, Option<Export>>,
) -> Reply<Plan> {
    if job.inner().is_some() {
        return Err("导出任务不能修改资源".into());
    }
    let catalog = current(&state)?;
    let (module, game) = {
        let session = state.lock().unwrap();
        (
            session.module.clone().ok_or("请先打开 MOD")?,
            session.game.clone(),
        )
    };
    tauri::async_runtime::spawn_blocking(move || {
        let result = match token {
            Some(t) => Catalog::open(&module, game.as_deref())
                .and_then(|updated| updated.edit(&request, Some(&t))),
            None => catalog.edit(&request, None),
        };
        result.map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}
