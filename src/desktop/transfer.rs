/*
 * [INPUT]: 当前会话、专用跨窗口剪贴板、系统文件选择器
 * [OUTPUT]: 转移计划、确认写入、复制粘贴和打开第二个 MOD
 * [POS]: 桌面资源编辑命令
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::{Export, Reply, Shared, current};
use anyhow::{Result, ensure};
use openbrf_studio::{
    Catalog,
    transfer::{self, Op, Plan, Request},
};
use std::{fs, io::Write, path::PathBuf};
use tauri::{Manager, State};

fn clip(path: PathBuf, cat: &Catalog, req: Option<Request>) -> Result<Request> {
    let mut chosen = if let Some(mut r) = req {
        let (module, game) = cat.directories();
        r.source = Some(module.into());
        r.source_game = game.map(Into::into);
        r.stamp = Some(transfer::stamp(cat)?);
        fs::create_dir_all(path.parent().unwrap())?;
        let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        tmp.write_all(&serde_json::to_vec(&r)?)?;
        tmp.persist(&path)?;
        r
    } else {
        ensure!(
            path.is_file() && path.metadata()?.len() < 8 * 1024 * 1024,
            "请先在 Studio 窗口复制资源"
        );
        serde_json::from_slice(&fs::read(&path)?)?
    };
    ensure!(
        matches!(chosen.op, Op::Copy | Op::Full | Op::Cut)
            && chosen.stamp.is_some()
            && chosen.source.is_some(),
        "剪贴板无效"
    );
    chosen.archive.clear();
    Ok(chosen)
}

#[tauri::command]
pub(super) async fn resource_clip(
    app: tauri::AppHandle,
    request: Option<Request>,
    state: State<'_, Shared>,
) -> Reply<Request> {
    let cat = current(&state)?;
    let path = app
        .path()
        .app_cache_dir()
        .map_err(|e| e.to_string())?
        .join("brf-clipboard.json");
    tauri::async_runtime::spawn_blocking(move || {
        clip(path, &cat, request).map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub(super) async fn resource_input(kind: String) -> Reply<Option<PathBuf>> {
    let picker = rfd::AsyncFileDialog::new();
    let file = match kind.as_str() {
        "dds" | "obj" => {
            picker
                .add_filter(kind.clone(), &[kind.as_str()])
                .pick_file()
                .await
        }
        "mod" | "history" => picker.set_title("选择 MOD 目录").pick_folder().await,
        _ => return Err("文件类型不支持".into()),
    };
    let path = file.map(|f| f.path().to_owned());
    if kind == "mod"
        && let Some(dir) = &path
    {
        if !dir.join("module.ini").is_file() {
            return Err("缺少 module.ini".into());
        }
        std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
            .arg("--module")
            .arg(dir)
            .spawn()
            .map(|mut child| std::thread::spawn(move || child.wait()))
            .map_err(|e| e.to_string())?;
    }
    Ok(path)
}

#[tauri::command]
pub(super) async fn resource_plan(
    request: Request,
    token: Option<String>,
    state: State<'_, Shared>,
    job: State<'_, Option<Export>>,
) -> Reply<Plan> {
    if job.inner().is_some() {
        return Err("导出任务不能修改资源".into());
    }
    let cat = current(&state)?;
    tauri::async_runtime::spawn_blocking(move || {
        let (root, game) = cat.directories();
        let result = Catalog::open(root, game).and_then(|fresh| {
            if transfer::stamp(&cat)? != transfer::stamp(&fresh)? {
                anyhow::bail!("资源目录已变化，请先重新扫描")
            }
            transfer::transfer(&fresh, &request, token.as_deref())
        });
        result.map_err(|e| format!("{e:#}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[test]
fn clip_reopens_in_an_independent_catalog_and_refuses_stale_ids() {
    let base = tempfile::tempdir().unwrap();
    let tmp = base.path();
    fs::create_dir(tmp.join("CommonRes")).unwrap();
    let source = tmp.join("source");
    let target = tmp.join("target");
    for dir in [&source, &target] {
        fs::create_dir(dir).unwrap();
        fs::create_dir(dir.join("Resource")).unwrap();
        fs::write(dir.join("module.ini"), "").unwrap();
    }
    let open = |d: &std::path::Path| Catalog::open(d, Some(tmp)).unwrap();
    let execute = |c: &Catalog, r: &Request| {
        let plan = transfer::transfer(c, r, None).unwrap();
        transfer::transfer(c, r, Some(&plan.token)).unwrap()
    };
    let request = |j| serde_json::from_value::<Request>(j).unwrap();
    execute(
        &open(&source),
        &request(
            serde_json::json!({"op":"material","archive":"from.brf","create":true,"name":"iron"}),
        ),
    );
    let file = tmp.join("local-cache/clip.json");
    let copy = request(serde_json::json!({"op":"full","pick":{"materials":[0]}}));
    clip(file.clone(), &open(&source), Some(copy)).unwrap();
    let mut paste = clip(file, &open(&target), None).unwrap();
    paste.archive = "to.brf".into();
    paste.create = true;
    execute(&open(&target), &paste);
    assert_eq!(
        open(&target).materials().next().unwrap().record.name,
        "iron"
    );
    execute(
        &open(&source),
        &request(serde_json::json!({"op":"rename","pick":{"materials":[0]},"name":"bronze"})),
    );
    paste.archive = "new.brf".into();
    assert!(
        transfer::transfer(&open(&target), &paste, None)
            .err()
            .unwrap()
            .to_string()
            .contains("复制后来源已变化")
    );
}
