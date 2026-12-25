# src/resources/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 关联 BRF 贴图定义与实际 DDS，保留被覆盖及未注册的文件。
- `sequence.rs` 依据 BRF 标志位把序列贴图关联到每一帧的实际文件和索引。
- `export.rs` 按来源或序列帧选择贴图，读取元数据并拒绝覆盖已有 PNG。
- `references.rs` 从资源名反查材质、网格、物品和兵种。
- `deep.rs` 按 BRF 区段和唯一贴图分配任务，记录进度，按索引汇总异常，仅复用未变化文件的成功结果。
- `helmets.rs` 找出挂接方式与模型不符的头盔，算出换到头骨坐标的变换。
- `checks.rs` 汇总静态引用、贴图缺帧、默认装备和可选的深度解码检查。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
