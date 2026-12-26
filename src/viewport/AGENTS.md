# src/viewport/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 导出场景、镜头、渲染器和无窗口出图。
- `scene.rs` 把网格或穿戴方案装配成场景，解析材质、贴图、动作与挂点，并按当前姿态拾取部件。
- `rig.rs` 求值骨骼姿态和蒙皮矩阵，换算随身装备的携带位。
- `camera.rs` 负责取景、环绕、平移、缩放和拾取射线。
- `gpu.rs` 管理管线、几何与贴图缓存，把一帧编码到目标贴图。块压缩贴图原样上传。
- `shader.wgsl` 按 [预览约定](../../docs/rendering.md) 着色。
- `offscreen.rs` 在没有窗口时出图。
- `tests.rs` 用真实 MOD 检查取景、拾取、动作插值和动作选择。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
