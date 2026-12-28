# tests/
> L2 | 父级 [项目规范](../AGENTS.md)

- `corpus.rs` 在公开的真实 MOD 上核对几何、动作、贴图、写回、跨 MOD 迁移、损坏文件和常驻服务。语料由 [scripts/](../scripts/AGENTS.md) 下载，缺少时跳过。
- `facts/` 保存独立实现从真实 MOD 得出的摘要、数量和统计值，不含游戏资源。
- `import.rs` 核对公开的 GLB、FBX 模型导入后每段动画的形状、贴图颜色和坐标、骨骼编号、动作表和受击范围，把真实模型改写成整数顶点、WebP 和变换过的贴图后再核对一遍，以及重新导入、撤销和拒绝条件。模型由 [scripts/](../scripts/AGENTS.md) 下载。
- `merge.rs` 在公开 MOD 之间合并物品和兵种，把两边的编号还原成名称后逐项比较，核对内容包、重复合并和撤销。
- `helmets.rs` 在真实头盔上制造挂接错误，核对诊断和修正结果，并确认公开 MOD 没有误报。
- `smd.rs` 核对 SMD 导出的数值和骨骼姿势，以及导入后的形状、权重、动画和拒绝条件。
- `reference/smd.py` 用 numpy 直接从 BRF 计算 SMD 应有的数值，写入 `facts/smd.json`。
- `reference/gltf.py` 按 glTF 规范用 numpy 计算模型每段动画的蒙皮结果、贴图坐标和形变，写入 `facts/models.json`。
- `reference/facts.py` 生成 `facts/`。BRF 按公开模板读取，DDS 由 Pillow 解码，不依赖本项目代码。
- [support/](support/AGENTS.md) 生成临时 MOD 和 BRF，提供预览、试穿、标签跳转、筛选、动作栏、骨骼模型和内容合并用例。
- `window.rs` 在无界面引擎中操作窗口，验证专注预览、详情、动作、选择、筛选、编辑、跨窗口迁移、撤销、导入、检查、Agent 交接和导出，骨骼模型导入、动作与受击范围编辑、界面语言，在真实 MOD 的副本上写入并逐字节核对。
- `textures.rs` 覆盖同名来源、序列帧定位、并行检查顺序、取消、缓存失效、逐块解码和无覆盖的原尺寸 PNG 导出。
- `transfer.rs` 验证 BRF 新建、跨包剪贴、缺失动画补齐、冲突改名、历史与路径限制。
- `edits.rs` 校验写入确认、备份完整性、外部冲突和多步回退。
- `queries.rs` 验证 MCP 自动刷新和更新隔离，通过实际二进制校验通用 Skill、批量检查、同名分件与重名消歧、查询和失败退出码。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
