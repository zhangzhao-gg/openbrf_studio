# src/import/
> L2 | 父级 [内核地图](../AGENTS.md)

- `mod.rs` 按扩展名选择读取器，定义与格式无关的 Scene，检查节点层级，限制外部文件的位置和取样数量。
- `gltf.rs` 读取 GLB 和 glTF 的节点、蒙皮、形变、材质贴图与动画，换算旧式材质和贴图变换，说明读不了的压缩。
- `accessor.rs` 读取 glTF 数据块里的数值，把用整数保存的顶点换算成小数，核对边界。
- `fbx.rs` 用 ufbx 读取 FBX，单位和坐标轴在读取时统一。
- `smd.rs` 把 SMD 的骨骼和姿势作为新骨架读取，对应到已有骨架的导入在 `../transfer/smd.rs`。
- `model.rs` 把 Scene 换算成 BRF 的骨架、网格和逐帧旋转，去掉控制骨骼，改挂靠位移带动的骨骼，报告丢掉的权重和皮肤误差。
- `slots.rs` 登记成种族或坐骑时，按引擎写死的编号重排骨骼，加上拿武器的定位点，补足骨骼数。头是根骨骼时不挪动它。
- `parts.rs` 把硬零件从骨架上拆开，换算成每个零件逐帧的位置，供做成场景物件的机械使用。

写入 MOD 由 [transfer/](../transfer/AGENTS.md) 的 `model.rs` 负责。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
