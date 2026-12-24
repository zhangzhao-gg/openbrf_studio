# ui/
> L2 | 父级 [项目规范](../AGENTS.md)

- `index.html` 定义欢迎页、Agent 入口、资源列表和连选提示、视口与属性面板。
- `style.css` 定义桌面布局、视觉样式和控件状态。
- `app.js` 协调资源操作、Tauri 资源加载、各页切换、Agent 交接、导出与重扫后的定位。
- `viewport.js` 使用 Three.js 按需绘制无试穿物品、组合网格和对比视图，管理相机和 GPU 资源。
- `material.js` 处理纹理通道、顶点色、透明和光照。
- [transfer/](transfer/AGENTS.md) 编辑菜单、选择文件、批量装备清单和确认写入。
- [agent/](agent/AGENTS.md) 提供当前选择、通用 Skill、本机剪贴板操作与重扫后的资源匹配。
- [meshes/](meshes/AGENTS.md) 协调网格选择、精度切换、组合取景和分件材质检视。
- [resources/](resources/AGENTS.md) 查看材质与贴图通道，播放序列，跳转引用和资源检查结果。
- [scene/](scene/AGENTS.md) 按骨骼和物品挂点组合兵种模型，采样动作、取景并选择部件。
- [workbench/](workbench/AGENTS.md) 协调资源浏览、受控修改、装备试穿、对比与播放。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
