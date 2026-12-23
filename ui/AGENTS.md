# ui/
> L2 | 父级 [项目规范](../AGENTS.md)

- `index.html` 定义欢迎页、资源列表、视口和属性面板。
- `style.css` 定义桌面布局、视觉样式和控件状态。
- `app.js` 通过 Tauri 调用资源查询，管理选择状态并过滤过期响应。
- `viewport.js` 使用 Three.js 按需绘制网格和对比视图，管理相机和 GPU 资源。
- `material.js` 处理纹理通道、顶点色、透明和光照。
- [resources/](resources/AGENTS.md) 查看材质与贴图通道，播放序列，跳转引用和资源检查结果。
- [scene/](scene/AGENTS.md) 按骨骼和物品挂点组合兵种模型，采样动作、取景并选择部件。
- [workbench/](workbench/AGENTS.md) 协调资源浏览、受控修改、装备试穿、对比与播放。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
