/*
 * [INPUT]: Cargo 身份、官网签名清单、用户明确批准后由 Agent 回传的确认值
 * [OUTPUT]: 独立 update check/install、Linux 提权安装入口、桌面检查、桌面与常驻服务共享的运行锁
 * [POS]: CLI 与桌面共用的升级边界，安装细节交给 install
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod install;
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, ensure};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, env, fs, path::Path, process::Command};

const APP: &str = env!("CARGO_PKG_NAME");
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const ORIGIN: &str = "https://openbrfstudio.okethan.com";
const PUBLIC: &str = "057c5fd6c14b3ed6b87988515f3e6055fb33664bcb2135d3dd1378f52ab1fce0";

#[derive(clap::Subcommand)]
pub enum Update {
    /// 仅读取签名版本清单，不下载程序
    Check,
    /// 先向用户说明版本与变化，获得本次明确同意后才能安装
    Install {
        #[arg(long)]
        confirm: String,
    },
    /// 由 install 以管理员身份启动，从标准输入接收签名清单和安装包
    #[cfg(target_os = "linux")]
    #[command(hide = true)]
    Apply,
}

#[derive(Deserialize)]
struct Envelope {
    payload: String,
    signature: String,
}
#[derive(Deserialize)]
struct Release {
    app: String,
    version: String,
    changes: Vec<String>,
    packages: BTreeMap<String, Package>,
}
#[derive(Deserialize)]
struct Package {
    path: String,
    sha256: String,
    bytes: u64,
}

fn verify(bytes: &[u8], key: &VerifyingKey) -> Result<Release> {
    let envelope: Envelope = serde_json::from_slice(bytes)?;
    let signature = Signature::from_slice(&hex::decode(envelope.signature)?)?;
    key.verify_strict(envelope.payload.as_bytes(), &signature)
        .context("更新清单签名无效")?;
    let release: Release = serde_json::from_str(&envelope.payload)?;
    ensure!(release.app == APP, "更新清单属于其他应用");
    ensure!(
        !release.changes.is_empty() && release.changes.iter().all(|s| !s.trim().is_empty()),
        "缺少更新说明"
    );
    Ok(release)
}

fn newer(current: &str, latest: &str) -> Result<bool> {
    let version = Version::parse(latest)?;
    ensure!(
        version.pre.is_empty() && version.build.is_empty(),
        "仅接受稳定版"
    );
    Ok(version > Version::parse(current)?)
}

fn platform() -> String {
    format!("{}-{}", env::consts::OS, env::consts::ARCH)
}

/// Windows 系统目录里的程序。系统不一定装在 C 盘，环境变量又能被改写，所以向系统查询。
#[cfg(windows)]
fn system(program: &str) -> Result<std::path::PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut buffer = [0u16; 260];
    // SAFETY: 指针指向可写的缓冲区，长度与它一致。
    let length = unsafe { GetSystemDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) };
    // 失败时返回 0，放不下时返回所需长度
    let path = buffer.get(..length as usize).filter(|p| !p.is_empty());
    let path = path.context("无法取得 Windows 系统目录")?;
    Ok(Path::new(&std::ffi::OsString::from_wide(path)).join(program))
}

fn curl(path: &str, limit: u64, timeout: &str) -> Result<Command> {
    #[cfg(windows)]
    let binary = system("curl.exe")?;
    #[cfg(not(windows))]
    let binary = Path::new("/usr/bin/curl");
    let mut cmd = Command::new(binary);
    cmd.args([
        "-q",
        "--proto",
        "=https",
        "--fail",
        "--silent",
        "--show-error",
        "--connect-timeout",
        "4",
        "--max-time",
        timeout,
        "--max-filesize",
        &limit.to_string(),
        "--globoff",
        &format!("{ORIGIN}{path}"),
    ]);
    Ok(cmd)
}

fn fetch() -> Result<Vec<u8>> {
    let output = curl(&format!("/updates/{APP}.json"), 65536, "8")?
        .output()
        .context("无法运行系统 curl")?;
    ensure!(
        output.status.success() && output.stdout.len() <= 65536,
        "无法检查新版，请稍后重试。{}",
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(output.stdout)
}

fn now() -> Result<u128> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos())
}

fn ticket(bytes: &[u8], exe: &Path, issued: u128) -> String {
    let mut hash = Sha256::new();
    hash.update(format!("{APP}\0{CURRENT}\0{}\0", platform()));
    hash.update(exe.as_os_str().as_encoded_bytes());
    hash.update(Sha256::digest(bytes));
    hash.update(issued.to_le_bytes());
    format!("{issued}.{}", hex::encode(hash.finalize()))
}

fn plan(bytes: &[u8], key: &VerifyingKey, exe: &Path, command: &Update) -> Result<Value> {
    let release = verify(bytes, key)?;
    let available = newer(CURRENT, &release.version)?;
    let package = release.packages.get(&platform());
    let can_install = available && package.is_some();
    let time = now()?;
    if let Update::Install { confirm } = command {
        let issued = confirm
            .split_once('.')
            .and_then(|(n, _)| n.parse::<u128>().ok())
            .unwrap_or(0);
        ensure!(
            can_install && issued > 0 && issued <= time && *confirm == ticket(bytes, exe, issued),
            "没有匹配的更新确认，请重新检查版本与变化并征得同意"
        );
        let _guard = lock(true)?;
        consume(&cache()?.join("last-install"), issued)?;
        let package = package.context("当前平台无安装包")?;
        return install::apply(exe, package, &release.version, bytes);
    }
    Ok(
        json!({"app":APP, "current":CURRENT, "latest":release.version,
        "platform":platform(), "supported":package.is_some(), "available":available,
        "changes":release.changes, "requires_approval":can_install,
        "confirmation_token":can_install.then(|| ticket(bytes,exe,time))}),
    )
}

pub fn run(command: &Update) -> Result<Value> {
    let mut public = [0; 32];
    hex::decode_to_slice(PUBLIC, &mut public)?;
    let key = VerifyingKey::from_bytes(&public)?;
    #[cfg(target_os = "linux")]
    if let Update::Apply = command {
        install::receive(std::io::stdin().lock(), &key, install::apt)?;
        return Ok(Value::Null);
    }
    plan(
        &fetch()?,
        &key,
        &env::current_exe()?.canonicalize()?,
        command,
    )
}

// ---- 各进程共享读锁，安装时独占。锁随进程退出释放。 ----
fn cache() -> Result<std::path::PathBuf> {
    let home = env::home_dir().context("找不到用户目录")?;
    let dir = home.join(".cache").join(APP);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

// ---- 独占锁内消费本次确认，同一版本也不能沿用上次授权。 ----
fn consume(record: &Path, issued: u128) -> Result<()> {
    use std::io::Write;
    if record.try_exists()? {
        let last = fs::read_to_string(record)?.parse::<u128>()?;
        ensure!(issued > last, "本次确认已失效，请重新检查并询问用户");
    }
    let mut tmp = tempfile::NamedTempFile::new_in(record.parent().context("缺少缓存目录")?)?;
    write!(tmp, "{issued}")?;
    tmp.persist(record)?;
    Ok(())
}

pub(super) fn lock(exclusive: bool) -> Result<fs::File> {
    let dir = cache()?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(dir.join("update.lock"))?;
    if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    }
    .context("应用或更新仍在运行，请保存工作、退出应用后再试")?;
    Ok(file)
}

#[cfg(feature = "desktop")]
pub fn desktop(exporting: bool) -> Result<fs::File> {
    let guard = lock(false)?;
    if !exporting && env::var_os("OPENBRF_NO_UPDATE_CHECK").is_none() {
        std::thread::spawn(|| {
            if let Ok(info) = run(&Update::Check)
                && info["requires_approval"] == true
            {
                let changes = info["changes"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("\n");
                let latest = info["latest"].as_str().unwrap_or_default();
                rfd::MessageDialog::new().set_title(format!("{APP} 有新版本"))
                    .set_description(format!("{CURRENT} → {latest}\n\n{changes}\n\n复制提示词给 Agent，确认后再更新。当前版本可以继续使用。"))
                    .show();
            }
        });
    }
    Ok(guard)
}
