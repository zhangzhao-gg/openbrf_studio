# src/resources/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 关联 BRF 贴图定义与实际 DDS，保留被覆盖及未注册的文件。
- `export.rs` 按来源选择贴图，读取元数据并拒绝覆盖已有 PNG。
- `references.rs` 从资源名反查材质、网格、物品和兵种。
- `checks.rs` 汇总静态引用、默认装备和可选的深度解码检查。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
