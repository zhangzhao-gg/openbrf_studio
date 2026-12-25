/*
 * [INPUT]: Catalog 中的网格、穿戴方案、动作与贴图
 * [OUTPUT]: Scene、Camera、Renderer 与无窗口出图
 * [POS]: 桌面视口和命令行出图共用的三维预览
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 几何与贴图直接从资源库上传到 GPU，不经过 WebView。
mod camera;
mod gpu;
mod offscreen;
mod rig;
mod scene;
pub use camera::Camera;
pub use gpu::{Mode, Renderer, View};
pub use offscreen::Offscreen;
pub use scene::{Motion, Orientation, Scene};
