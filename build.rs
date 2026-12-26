/*
 * [INPUT]: 桌面功能开关、目标系统和应用图标
 * [OUTPUT]: Windows 程序的图标与清单
 * [POS]: Cargo 构建入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
fn main() {
    println!("cargo:rerun-if-changed=icons/icon.ico");
    #[cfg(feature = "desktop")]
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        winresource::WindowsResource::new()
            .set_icon("icons/icon.ico")
            .set_manifest(include_str!("icons/windows.manifest"))
            .compile()
            .expect("无法写入 Windows 资源");
    }
}
