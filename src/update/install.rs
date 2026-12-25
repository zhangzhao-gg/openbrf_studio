/*
 * [INPUT]: 签名清单里的包信息、可选的 Windows 运行库、真实程序路径和用户确认的版本
 * [OUTPUT]: 校验后安装，便携包保留备份，校验或切换失败回退，Linux 由提权进程自行校验收到的包
 * [POS]: 更新模块唯一允许替换应用的入口，不进入 MOD 目录
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{APP, CURRENT, Package, curl};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
#[cfg(any(target_os = "macos", windows, test))]
use std::path::PathBuf;
use std::{fs, path::Path, process::Command};
#[cfg(target_os = "linux")]
use {
    super::{newer, platform, verify},
    ed25519_dalek::VerifyingKey,
    std::{
        fs::File,
        io::{self, Read, Write},
        os::unix::fs::PermissionsExt,
        process::Stdio,
    },
};

pub(super) fn verify_package(file: &Path, package: &Package) -> Result<()> {
    ensure!(fs::metadata(file)?.len() == package.bytes, "安装包大小不符");
    let digest = hex::encode(Sha256::digest(fs::read(file)?));
    ensure!(digest == package.sha256, "安装包摘要不符");
    Ok(())
}

fn download(package: &Package, output: &Path) -> Result<()> {
    ensure!(
        package.path.starts_with("/downloads/")
            && !package.path.contains("..")
            && package.bytes > 0
            && package.bytes <= 128 * 1024 * 1024,
        "更新包路径或大小异常"
    );
    let result = curl(&package.path, package.bytes, "120")?
        .arg("--output")
        .arg(output)
        .output()?;
    ensure!(
        result.status.success(),
        "下载失败，{}",
        String::from_utf8_lossy(&result.stderr)
    );
    verify_package(output, package)
}

fn check_version(exe: &Path, version: &str) -> Result<()> {
    let output = Command::new(exe).arg("--version").output()?;
    ensure!(
        output.status.success()
            && String::from_utf8_lossy(&output.stdout).trim() == format!("{APP} {version}"),
        "应用身份或版本与发布说明不一致"
    );
    Ok(())
}

#[cfg(any(target_os = "macos", windows, test))]
pub(super) fn replace(
    files: &[(PathBuf, PathBuf)],
    validate: impl FnOnce() -> Result<()>,
) -> Result<PathBuf> {
    let parent = files[0].0.parent().context("应用无父目录")?;
    let backup = tempfile::Builder::new()
        .prefix(&format!("{APP}-{CURRENT}-backup-"))
        .tempdir_in(parent)?;
    let mut moved = Vec::new();
    let result = (|| {
        for (old, new) in files {
            ensure!(
                old.exists() && !old.is_symlink() && new.exists() && !new.is_symlink(),
                "程序文件不完整"
            );
            let saved = backup.path().join(old.file_name().context("缺少文件名")?);
            fs::rename(old, &saved)?;
            moved.push((old, new, saved));
            fs::rename(new, old)?;
        }
        validate()
    })();
    let dir = backup.keep();
    if let Err(error) = result {
        for (old, new, saved) in moved.into_iter().rev() {
            let hint = || format!("自动恢复失败，原件在 {}", dir.display());
            if old.exists() {
                fs::rename(old, new).with_context(hint)?;
            }
            fs::rename(&saved, old).with_context(hint)?;
        }
        let _ = fs::remove_dir(dir);
        return Err(error);
    }
    Ok(dir)
}

#[cfg(target_os = "macos")]
fn install(exe: &Path, package: &Package, version: &str, _: &[u8]) -> Result<Value> {
    let relative = Path::new("Contents/MacOS").join(APP);
    let bundle = exe.ancestors().nth(3).context("找不到应用包")?;
    ensure!(
        bundle.extension().is_some_and(|v| v == "app") && bundle.join(&relative) == exe,
        "仅支持官网 .app，源码构建请在仓库更新"
    );
    let stage = tempfile::tempdir_in(bundle.parent().context("找不到安装目录")?)?;
    let zip = stage.path().join("release.zip");
    download(package, &zip)?;
    let unpack = stage.path().join("unpack");
    let status = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip)
        .arg(&unpack)
        .status()?;
    ensure!(status.success(), "解压失败");
    let app = unpack.join(if APP == "oh-my-scene" {
        "oh-my-scene.app"
    } else {
        "OpenBRF Studio/OpenBRF Studio.app"
    });
    let status = Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app)
        .status()?;
    ensure!(status.success(), "应用包校验失败");
    check_version(&app.join(relative), version)?;
    let backup = replace(&[(bundle.to_owned(), app)], || check_version(exe, version))?;
    Ok(json!(backup))
}

#[cfg(windows)]
fn install(exe: &Path, package: &Package, version: &str, _: &[u8]) -> Result<Value> {
    let root = exe.parent().context("缺少程序目录")?;
    let name = format!("{APP}.exe");
    ensure!(
        exe.ends_with(&name) && !root.ends_with("debug") && !root.ends_with("release"),
        "请在官网便携包中运行更新"
    );
    let stage = tempfile::tempdir_in(root)?;
    let zip = stage.path().join("release.zip");
    download(package, &zip)?;
    let unpack = stage.path().join("unpack");
    let status = Command::new(super::system(r"WindowsPowerShell\v1.0\powershell.exe")?)
        .args(["-NoProfile","-NonInteractive","-Command",
          "$ErrorActionPreference='Stop'; Expand-Archive -LiteralPath $env:STUDIO_ZIP -DestinationPath $env:STUDIO_DEST"])
        .env("STUDIO_ZIP", zip).env("STUDIO_DEST", &unpack).output()?;
    ensure!(status.status.success(), "无法解压更新包");
    let app = unpack.join(if APP == "oh-my-scene" {
        APP
    } else {
        "OpenBRF Studio"
    });
    check_version(&app.join(&name), version)?;
    let mut files = vec![(exe.to_owned(), app.join(name))];
    if APP == "oh-my-scene" && app.join("libunwind.dll").is_file() {
        for dll in ["WebView2Loader.dll", "libunwind.dll"] {
            if fs::read(root.join(dll))? != fs::read(app.join(dll))? {
                files.push((root.join(dll), app.join(dll)));
            }
        }
    }
    let backup = replace(&files, || check_version(exe, version))?;
    Ok(json!(backup))
}

/// 下载目录属于普通用户，等待授权期间里面的文件仍可能改变。
/// 所以把清单和安装包交给提权后的同一个程序，由它自己校验并安装收到的内容。
#[cfg(target_os = "linux")]
fn install(exe: &Path, package: &Package, version: &str, manifest: &[u8]) -> Result<Value> {
    ensure!(
        exe == Path::new("/usr/bin").join(APP),
        "只支持系统安装的官方 DEB"
    );
    let stage = tempfile::tempdir()?;
    let deb = stage.path().join("release.deb");
    download(package, &deb)?;
    let mut child = Command::new("/usr/bin/pkexec")
        .arg(exe)
        .args(["update", "apply"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .context("无法请求系统授权")?;
    let mut pipe = child.stdin.take().context("无法传送安装包")?;
    let sent = send(&mut pipe, manifest, File::open(&deb)?);
    drop(pipe);
    let output = child.wait_with_output()?;
    // 授权被拒绝时管道会提前关闭，先报告对方给出的原因
    ensure!(
        !matches!(output.status.code(), Some(126 | 127)),
        "没有获得系统授权，未安装"
    );
    ensure!(
        output.status.success(),
        "系统未完成安装。{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    sent?;
    check_version(exe, version)?;
    Ok(Value::Null)
}

/// 依次写入清单长度、清单和安装包。
#[cfg(target_os = "linux")]
pub(super) fn send(pipe: &mut impl Write, manifest: &[u8], mut deb: impl Read) -> Result<()> {
    pipe.write_all(&u32::try_from(manifest.len())?.to_le_bytes())?;
    pipe.write_all(manifest)?;
    io::copy(&mut deb, pipe)?;
    Ok(())
}

/// 在提权进程中运行。发送方不可信，只接受签名有效、版本更新、摘要相符的包，
/// 并把它写进只有当前用户能访问的目录后再安装。
#[cfg(target_os = "linux")]
pub(super) fn receive(
    mut input: impl Read,
    key: &VerifyingKey,
    install: impl FnOnce(&Path) -> Result<()>,
) -> Result<()> {
    let mut length = [0; 4];
    input.read_exact(&mut length)?;
    let length = u32::from_le_bytes(length);
    ensure!(length <= 65536, "更新清单过长");
    let mut manifest = vec![0; length as usize];
    input.read_exact(&mut manifest)?;
    let release = verify(&manifest, key)?;
    ensure!(newer(CURRENT, &release.version)?, "只能安装更新的版本");
    let package = release.packages.get(&platform());
    let package = package.context("当前平台无安装包")?;
    let stage = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in("/tmp")?;
    let deb = stage.path().join("release.deb");
    let mut file = File::create_new(&deb)?;
    io::copy(&mut input.take(package.bytes.saturating_add(1)), &mut file)?;
    drop(file);
    verify_package(&deb, package)?;
    install(&deb)
}

/// apt 会一并安装缺少的依赖，无法满足时不改动系统。
#[cfg(target_os = "linux")]
pub(super) fn apt(deb: &Path) -> Result<()> {
    let output = Command::new("/usr/bin/apt-get")
        .args(["install", "--yes", "--quiet", "--no-remove"])
        .args(["--option", "DPkg::Lock::Timeout=60"])
        .arg(deb)
        .env_clear()
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env("DEBIAN_FRONTEND", "noninteractive")
        .env("LC_ALL", "C.UTF-8")
        .stdin(Stdio::null())
        .output()
        .context("无法运行 apt-get")?;
    ensure!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(())
}

pub(super) fn apply(
    exe: &Path,
    package: &Package,
    version: &str,
    manifest: &[u8],
) -> Result<Value> {
    check_version(exe, CURRENT).context("本机程序已变化，请重新检查")?;
    let backup = install(exe, package, version, manifest)?;
    Ok(json!({"app":APP, "previous":CURRENT,"installed":version,"backup":backup}))
}
