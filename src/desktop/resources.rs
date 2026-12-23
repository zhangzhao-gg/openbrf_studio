/*
 * [INPUT]: 当前目录会话、资源索引编号和检查选项
 * [OUTPUT]: 材质与贴图索引、按需解码像素、引用和诊断
 * [POS]: 资源浏览与检查的桌面接口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Reply, Shared, current};
use openbrf_studio::resources::{Reference, check, users};
use serde_json::Value;
use tauri::{State, ipc::Response};

#[tauri::command]
pub(super) async fn asset_index(state: State<'_, Shared>) -> Reply<Value> {
    Ok(current(&state)?.resource_index())
}
#[tauri::command]
pub(super) async fn image_info(
    id: usize,
    state: State<'_, Shared>,
) -> Reply<openbrf_studio::resources::Info> {
    current(&state)?
        .image_info(id, None)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub(super) async fn read_dds(
    id: usize,
    small: Option<bool>,
    state: State<'_, Shared>,
) -> Reply<Response> {
    let c = current(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        c.image_pixels(id, small.unwrap_or(false))
            .map(Response::new)
            .map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub(super) async fn resource_users(
    kind: Reference,
    name: String,
    state: State<'_, Shared>,
) -> Reply<Value> {
    let c = current(&state)?;
    users(&c, kind, &name).map_err(|e| e.to_string())
}
#[tauri::command]
pub(super) async fn diagnostics(deep: bool, state: State<'_, Shared>) -> Reply<Value> {
    let c = current(&state)?;
    tauri::async_runtime::spawn_blocking(move || check(&c, deep).map_err(|e| format!("{e:#}")))
        .await
        .map_err(|e| e.to_string())?
}
