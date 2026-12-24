/*
 * [INPUT]: 当前目录会话、资源索引编号和检查选项
 * [OUTPUT]: 材质与贴图索引、按需解码像素、引用、诊断及进度与取消接口
 * [POS]: 资源浏览与检查的桌面接口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Reply, Shared, current};
use openbrf_studio::resources::{Reference, Scan, check_with_scan, users};
use serde_json::Value;
use std::sync::{Arc, Mutex};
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
#[derive(Default)]
pub(super) struct ActiveScan(Mutex<Option<(u32, Arc<Scan>)>>);

#[tauri::command]
pub(super) fn scan_progress(id: u32, cancel: bool, active: State<'_, ActiveScan>) -> Option<Value> {
    let guard = active.0.lock().unwrap();
    let (_, scan) = guard.as_ref().filter(|(current, _)| *current == id)?;
    if cancel {
        scan.cancel();
    }
    Some(scan.progress())
}

#[tauri::command]
pub(super) async fn diagnostics(
    deep: bool,
    id: Option<u32>,
    state: State<'_, Shared>,
    active: State<'_, ActiveScan>,
) -> Reply<Value> {
    let c = current(&state)?;
    let scan = deep.then(|| Arc::new(Scan::default()));
    if let Some(scan) = &scan {
        let mut slot = active.0.lock().unwrap();
        if slot.is_some() {
            return Err("上次检查还在结束，请稍后重试".into());
        }
        *slot = Some((id.unwrap_or_default(), scan.clone()));
    }
    let result = tauri::async_runtime::spawn_blocking(move || {
        check_with_scan(&c, scan.as_deref()).map_err(|e| format!("{e:#}"))
    })
    .await;
    if deep {
        active.0.lock().unwrap().take();
    }
    result.map_err(|e| e.to_string())?
}
