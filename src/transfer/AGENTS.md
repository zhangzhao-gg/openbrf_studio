# transfer/
> L2 | 父级 [内核](../AGENTS.md)

- `mod.rs` 统一请求、确认摘要和 BRF 注册，供 CLI 和桌面调用。
- `journal.rs` 为每次资源操作记录前后快照，校验路径、回滚并支持撤销重做。
- `copy.rs` 按来源收集模型、兵种装备、分件、LOD、材质、着色器回退链与贴图，分配目标名。
- `texture.rs` 匹配 DDS、序列、同名冲突和本体引用。
- `local.rs` 处理材质参数、本地记录改名、删除和剪切的引用约束。
- `obj.rs` 把静态三角网格与 UV、法线写为 BRF 模型。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
