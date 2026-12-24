# src/desktop/
> L2 | 父级 [内核地图](../AGENTS.md)

- `resources.rs` 提供材质和贴图目录、DDS 像素、引用与诊断结果，按请求编号查询进度和取消当前检查。
- `transfer.rs` 共享本机资源剪贴板，选择来源文件并转交迁移计划。
- `edit.rs` 提供编辑候选、临时材质试用和受当前 MOD 限制的修改。
- `export.rs` 管理一次性 PNG 渲染与保存，返回已请求的网格编号。输出路径仅由进程参数或系统保存窗口指定。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
