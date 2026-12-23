# src/warband/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 从游戏编译表建立独立索引，按编号分派查询。
- `tables.rs` 解析带本地化名称的物品、兵种、派系和装备引用。
- `skins.rs` 解析皮肤表中的基础身体、发型、脸部材质与骨架。
- `face.rs` 解码兵种的两组脸型、发型、胡须和形变权重。
- `outfit.rs` 决定预览穿戴方案、装备可选项和模型部件。
- `actions.rs` 按 actions.txt 保留动作变体、时间区间和对应的动画编号。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
