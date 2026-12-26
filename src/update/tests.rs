/*
 * [INPUT]: 临时文件、测试签名和模拟版本清单
 * [OUTPUT]: 确认隔离、拒绝篡改、恢复和包摘要回归
 * [POS]: 默认离线验证更新边界，真实 apt 安装仅在隔离环境显式运行
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::*;
use ed25519_dalek::{Signer, SigningKey};

fn fixture(app: &str, version: &str, notes: &str, target: &str) -> (Vec<u8>, VerifyingKey) {
    let key = SigningKey::from_bytes(&[42; 32]);
    let payload = json!({"app":app, "version":version,"changes":[notes],
        "packages":{(target):{"path":"/downloads/test.zip","bytes":1,"sha256":"test"}}})
    .to_string();
    let signature = hex::encode(key.sign(payload.as_bytes()).to_bytes());
    (
        json!({"payload":payload,"signature":signature})
            .to_string()
            .into_bytes(),
        key.verifying_key(),
    )
}

#[test]
fn signed_check_only_offers_newer_supported_versions() {
    assert!(newer("1.2.9", "1.2.10").unwrap());
    assert!(newer(CURRENT, "9.0.0-beta").is_err());
    for (version, target, offered) in [
        ("9.0.0", platform(), true),
        (CURRENT, platform(), false),
        ("0.0.1", platform(), false),
        ("9.0.0", "other".to_string(), false),
    ] {
        let (bytes, key) = fixture(APP, version, "说明", &target);
        let info = plan(&bytes, &key, Path::new("test"), &Update::Check).unwrap();
        assert_eq!(info["confirmation_token"].is_string(), offered);
        assert_eq!(info["requires_approval"], offered);
        assert_eq!(info["changes"][0], "说明");
    }
}

#[test]
fn rejection_before_download() {
    let exe = Path::new("test");
    let (bytes, key) = fixture(APP, "9.0.0", "说明", &platform());
    let command = Update::Install {
        confirm: ticket(&bytes, exe, now().unwrap()),
    };
    let changed = fixture(APP, "9.0.0", "不同说明", &platform()).0;
    for (data, path) in [(&changed, exe), (&bytes, Path::new("different"))] {
        assert!(
            plan(data, &key, path, &command)
                .unwrap_err()
                .to_string()
                .contains("重新检查")
        );
    }
    let forged = String::from_utf8(bytes).unwrap().replace("9.0.0", "9.1.0");
    assert!(verify(forged.as_bytes(), &key).is_err());
    assert!(verify(&fixture("other", "9.0.0", "说明", &platform()).0, &key).is_err());
    assert!(verify(&fixture(APP, "9.0.0", "", &platform()).0, &key).is_err());
}

#[test]
fn approval_is_consumed_once() {
    let tmp = tempfile::tempdir().unwrap();
    let record = tmp.path().join("last");
    consume(&record, 100).unwrap();
    assert!(consume(&record, 100).is_err());
    assert!(consume(&record, 99).is_err());
    consume(&record, 101).unwrap();
}

#[test]
fn bad_package_never_installs() {
    let tmp = tempfile::NamedTempFile::new().unwrap();
    fs::write(tmp.path(), b"wrong").unwrap();
    let package = Package {
        path: String::new(),
        bytes: 5,
        sha256: hex::encode(Sha256::digest(b"right")),
    };
    assert!(install::verify_package(tmp.path(), &package).is_err());
    fs::write(tmp.path(), b"right").unwrap();
    install::verify_package(tmp.path(), &package).unwrap();
}

#[test]
fn failed_validation_restores_files_and_success_keeps_originals() {
    let tmp = tempfile::tempdir().unwrap();
    let files =
        ["binary", "library"].map(|n| (tmp.path().join(n), tmp.path().join(format!("new-{n}"))));
    for (old, new) in &files {
        fs::write(old, "previous").unwrap();
        fs::write(new, "fresh").unwrap();
    }
    assert!(install::replace(&files, || anyhow::bail!("invalid")).is_err());
    for (old, _) in &files {
        assert_eq!(fs::read_to_string(old).unwrap(), "previous");
    }
    let backup = install::replace(&files, || Ok(())).unwrap();
    for (old, _) in &files {
        assert_eq!(fs::read_to_string(old).unwrap(), "fresh");
        assert_eq!(
            fs::read_to_string(backup.join(old.file_name().unwrap())).unwrap(),
            "previous"
        );
    }
}

#[cfg(windows)]
#[test]
fn system_programs_are_found_on_any_drive() {
    assert!(system("curl.exe").unwrap().is_file());
    let shell = r"WindowsPowerShell\v1.0\powershell.exe";
    assert!(system(shell).unwrap().is_file());
}

#[cfg(target_os = "linux")]
mod privileged {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    /// 签名清单与安装包组成的传输内容。
    fn parcel(version: &str, signed: &[u8], sent: &[u8]) -> (Vec<u8>, VerifyingKey) {
        let key = SigningKey::from_bytes(&[42; 32]);
        let payload = json!({"app":APP, "version":version, "changes":["说明"],
            "packages":{(platform()):{"path":"/downloads/test.deb","bytes":signed.len(),
            "sha256":hex::encode(Sha256::digest(signed))}}})
        .to_string();
        let signature = hex::encode(key.sign(payload.as_bytes()).to_bytes());
        let manifest = json!({"payload":payload, "signature":signature}).to_string();
        let mut out = vec![];
        install::send(&mut out, manifest.as_bytes(), sent).unwrap();
        (out, key.verifying_key())
    }

    #[test]
    fn the_verified_copy_is_what_gets_installed() {
        let (data, key) = parcel("9.0.0", b"official", b"official");
        let mut installed = vec![];
        install::receive(&data[..], &key, |deb| {
            let folder = fs::metadata(deb.parent().unwrap())?;
            assert_eq!(folder.permissions().mode() & 0o777, 0o700);
            installed = fs::read(deb)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(installed, b"official");
    }

    #[test]
    fn altered_or_older_packages_are_refused() {
        let refused = |(data, key): (Vec<u8>, VerifyingKey)| {
            let result = install::receive(&data[..], &key, |_| panic!("不应安装"));
            result.unwrap_err().to_string()
        };
        assert!(refused(parcel("9.0.0", b"official", b"replaced")).contains("摘要"));
        assert!(refused(parcel("9.0.0", b"official", b"official and more")).contains("大小"));
        assert!(refused(parcel(CURRENT, b"official", b"official")).contains("更新的版本"));
        let other = SigningKey::from_bytes(&[7; 32]).verifying_key();
        let (data, _) = parcel("9.0.0", b"official", b"official");
        assert!(refused((data, other)).contains("签名"));
    }

    fn installed(package: &str) -> bool {
        let query = Command::new("dpkg-query")
            .args(["--show", "--showformat=${db:Status-Status}", package])
            .output();
        query.unwrap().stdout == b"installed"
    }

    fn deb(folder: &Path, package: &str, depends: &str) -> std::path::PathBuf {
        let root = folder.join(package);
        fs::create_dir_all(root.join("DEBIAN")).unwrap();
        let control = format!(
            "Package: {package}\nVersion: 1.0\nArchitecture: all\n{depends}\
             Maintainer: OpenBRF Studio\nDescription: update test\n"
        );
        fs::write(root.join("DEBIAN/control"), control).unwrap();
        let file = folder.join(format!("{package}.deb"));
        let mut build = Command::new("dpkg-deb");
        build.arg("--build").args([&root, &file]);
        assert!(build.output().unwrap().status.success());
        file
    }

    /// 会改动系统，由 CI 在一次性的机器上以 root 运行。
    #[test]
    #[ignore = "需要 root"]
    fn apt_installs_the_package_or_leaves_the_system_alone() {
        let folder = tempfile::tempdir().unwrap();
        let receive = |file: std::path::PathBuf| {
            let bytes = fs::read(file).unwrap();
            let (data, key) = parcel("9.0.0", &bytes, &bytes);
            install::receive(&data[..], &key, install::apt)
        };
        receive(deb(folder.path(), "studio-update-test", "")).unwrap();
        assert!(installed("studio-update-test"));
        let broken = deb(
            folder.path(),
            "studio-update-broken",
            "Depends: studio-no-such-package\n",
        );
        assert!(receive(broken).is_err());
        assert!(!installed("studio-update-broken"));
        let purge = ["purge", "--yes", "studio-update-test"];
        assert!(
            Command::new("apt-get")
                .args(purge)
                .output()
                .unwrap()
                .status
                .success()
        );
    }
}
