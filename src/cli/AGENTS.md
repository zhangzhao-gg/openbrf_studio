# src/cli/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 声明独立更新命令，分发 transfer 计划和确认、声明批量检查、交互预览与命令行参数并选择文本或 JSON 输出。
- `edit.rs` 将修改与回退参数转换成共享编辑请求。
- `query.rs` 组合文本筛选、材质参数、列表与网格定位参数。
- `mesh.rs` 为 inspect、view 和 render 解析同一选集，保留同包同级重名分件并提取不含顶点数组的分件信息。
- `serve.rs` 在标准输入输出上提供 MCP 服务，区分只读与写入工具，限定可访问目录，保留最近四份索引，更新命令独立于服务。
- `import.rs` 导入带骨骼动画的外来模型，参数和 JSON 设置合成一次 transfer 请求。
- `merge.rs` 合并物品和兵种、生成内容包、复制 MOD。
- `smd.rs` 将选中的网格或一段动画导出为新的 SMD 文件。
- `render.rs` 用 [viewport/](../viewport/AGENTS.md) 将无试穿物品、网格和角色输出为 PNG，不需要窗口。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
