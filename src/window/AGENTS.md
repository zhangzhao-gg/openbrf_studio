# src/window/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 启动窗口，摆放顶栏、工具栏、三维视口、贴图工具栏、播放控制和状态栏。
- `model.rs` 界面状态。在后台线程读取和装配，丢弃过期结果，重新扫描后恢复选择。
- `selection.rs` 单选、连选、整组和同级切换的规则。
- `filter.rs` 页面、来源范围、资源包或阵营与关键词的筛选规则。
- `stage.rs` 界面与渲染线程共享的场景、动作和镜头。
- `commands.rs` 右键菜单、系统菜单栏和快捷键共用的命令表。
- `browser.rs` 左栏的虚拟列表与筛选控件。
- `inspector.rs` 右栏的装备、兵种、材质和贴图属性。
- `mesh.rs` 右栏的网格属性、模型精度和同名材质。
- `editor.rs` 单个资源包的材质、贴图和变换修改，确认前只影响预览。
- `transfer.rs` 资源操作表单、变更预览、确认写入与撤销重做。
- `kit.rs` 选择要复制的兵种装备。
- `motions.rs` 选择要复制的动作。
- `checks.rs` 资源检查清单、深度检查的进度与取消。
- `agent.rs` 交给 Agent 的说明与只读命令。
- `export.rs` 导出视口画面、原尺寸贴图，以及网格和动画的 SMD。
- `dialogs.rs` 各对话框共用的外壳。
- `widgets.rs` 各面板共用的控件。
- `theme.json` 深色主题的颜色与圆角。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
