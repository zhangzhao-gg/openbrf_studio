/*
 * [INPUT]: Catalog 中的网格、穿戴方案、动作与贴图
 * [OUTPUT]: Scene、Camera、Renderer 与无窗口出图
 * [POS]: 桌面视口和命令行出图共用的三维预览
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 几何与贴图直接从资源库上传到 GPU。
mod camera;
mod gpu;
mod marks;
mod offscreen;
mod rig;
mod scene;
#[cfg(test)]
mod tests;
pub use camera::Camera;
pub use gpu::{Mode, Renderer, View};
pub use marks::{Grip, Joint, Marks};
pub use offscreen::Offscreen;
pub use scene::{Channel, Draft, Motion, Orientation, Scene};
