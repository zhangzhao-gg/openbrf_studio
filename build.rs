/*
 * [INPUT]: 桌面功能开关和 Tauri 配置
 * [OUTPUT]: 桌面构建元数据
 * [POS]: Cargo 构建入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
fn main() {
    #[cfg(feature = "desktop")]
    tauri_build::build()
}
