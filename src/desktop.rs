/*
 * [INPUT]: Tauri、rfd、Catalog 和通用 Agent Skill
 * [OUTPUT]: 启动时只读检查版本、本机调用信息、资源迁移、初始选集、窗口、资源查询、可取消的检查与确认后编辑
 * [POS]: 界面与资源库的通信层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 桌面前端只能访问选中的目录与已索引的资源。
use openbrf_studio::{Catalog, Geometry};
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tauri::State;
mod edit;
mod export;
mod resources;
mod transfer;
pub use export::Export;
type Reply<T> = Result<T, String>;

pub enum Task {
    View(Vec<usize>, Option<Value>),
    Export(Export),
}

struct Session {
    initial_meshes: Vec<usize>,
    initial_actor: Option<Value>,
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    catalog: Option<Arc<Catalog>>,
}
type Shared = Mutex<Session>;
fn current(state: &Shared) -> Reply<Arc<Catalog>> {
    state
        .lock()
        .unwrap()
        .catalog
        .clone()
        .ok_or_else(|| "请先打开 MOD".into())
}

// 仅在本机界面生成调用信息。普通 scan 和资源 JSON 保持不含绝对目录。
#[tauri::command]
fn agent_info(state: State<'_, Shared>) -> Reply<Value> {
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    let catalog = current(&state).ok();
    let dirs = catalog.as_ref().map(|c| c.directories());
    Ok(json!({
        "skill": super::SKILL, "program":program,
        "platform":std::env::consts::OS, "version": env!("CARGO_PKG_VERSION"),
        "module":dirs.map(|d|d.0), "game":dirs.and_then(|d|d.1),
    }))
}

#[tauri::command]
async fn load_project(mode: String, state: State<'_, Shared>) -> Reply<Option<Value>> {
    if mode == "startup"
        && let Ok(c) = current(&state)
    {
        let mut data = c.library();
        data["initial_meshes"] = json!(state.lock().unwrap().initial_meshes);
        data["initial_actor"] = json!(state.lock().unwrap().initial_actor);
        return Ok(Some(data));
    }
    let (mut module, mut game) = {
        let s = state.lock().unwrap();
        (s.module.clone(), s.game.clone())
    };
    if matches!(mode.as_str(), "module" | "game") {
        let title = if mode == "game" {
            "选择含 CommonRes 的战团本体目录"
        } else {
            "选择含 module.ini 的 MOD 目录"
        };
        let Some(p) = rfd::AsyncFileDialog::new()
            .set_title(title)
            .pick_folder()
            .await
        else {
            return Ok(None);
        };
        if mode == "game" {
            game = Some(p.path().into())
        } else {
            module = Some(p.path().into())
        }
    }
    let Some(folder) = module.clone() else {
        return Ok(None);
    };
    let base = game.clone();
    let (catalog, data) = tauri::async_runtime::spawn_blocking(move || {
        let c = Catalog::open(&folder, base.as_deref()).map_err(|e| format!("{e:#}"))?;
        let data = c.library();
        Ok::<_, String>((Arc::new(c), data))
    })
    .await
    .map_err(|e| e.to_string())??;
    *state.lock().unwrap() = Session {
        initial_meshes: Vec::new(),
        initial_actor: None,
        module,
        game,
        catalog: Some(catalog),
    };
    Ok(Some(data))
}

#[tauri::command]
fn inspect_mesh(id: usize, state: State<'_, Shared>) -> Reply<Value> {
    current(&state)?
        .trace(id)
        .map(|t| json!(t))
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn geometry(
    id: usize,
    frame: Option<u32>,
    blend: Option<Vec<(u32, f32)>>,
    state: State<'_, Shared>,
) -> Reply<Geometry> {
    current(&state)?
        .preview_geometry(id, frame.unwrap_or(0), blend.as_deref().unwrap_or_default())
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn preview(
    selection: openbrf_studio::warband::Selection,
    state: State<'_, Shared>,
) -> Reply<Value> {
    current(&state)?
        .preview(&selection)
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn animation(id: usize, state: State<'_, Shared>) -> Reply<openbrf_studio::Clip> {
    current(&state)?.clip(id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn texture(
    id: usize,
    name: String,
    small: Option<bool>,
    state: State<'_, Shared>,
) -> Reply<tauri::ipc::Response> {
    let c = current(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        c.map_pixels(id, &name, small.unwrap_or(false))
            .map(tauri::ipc::Response::new)
            .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub fn launch(
    module: Option<PathBuf>,
    game: Option<PathBuf>,
    task: Option<(Catalog, Task)>,
) -> anyhow::Result<()> {
    let mut ctx = tauri::generate_context!();
    let (catalog, initial_meshes, initial_actor, export) = match task {
        Some((c, Task::View(ids, actor))) => (Some(Arc::new(c)), ids, actor, None),
        Some((c, Task::Export(job))) => (Some(Arc::new(c)), Vec::new(), None, Some(job)),
        None => (None, Vec::new(), None, None),
    };
    let exporting = export.is_some();
    let _update_guard = crate::update::desktop(exporting)?;
    if exporting {
        let w = &mut ctx.config_mut().app.windows[0];
        w.visible = false;
        w.focus = false;
    }
    tauri::Builder::default()
        .manage(export)
        .manage(resources::ActiveScan::default())
        .setup(move |app| {
            if exporting {
                #[cfg(target_os = "macos")]
                app.set_activation_policy(tauri::ActivationPolicy::Accessory);
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(90));
                    eprintln!("{}", json!({"error":"渲染超时"}));
                    handle.exit(1);
                });
            }
            Ok(())
        })
        .manage(Mutex::new(Session {
            initial_meshes,
            initial_actor,
            module,
            game,
            catalog,
        }))
        .invoke_handler(tauri::generate_handler![
            agent_info,
            transfer::resource_clip,
            transfer::resource_input,
            transfer::resource_plan,
            resources::asset_index,
            resources::read_dds,
            resources::image_info,
            resources::resource_users,
            resources::diagnostics,
            resources::scan_progress,
            edit::edit_options,
            edit::edit_plan,
            edit::material_preview,
            export::export_job,
            export::finish_export,
            export::save_preview,
            load_project,
            inspect_mesh,
            geometry,
            preview,
            animation,
            texture
        ])
        .run(ctx)?;
    Ok(())
}
