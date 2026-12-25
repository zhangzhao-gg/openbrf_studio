# tests/
> L2 | 父级 [项目规范](../AGENTS.md)

- `corpus.rs` 在公开的真实 MOD 上核对几何、动作、贴图、写回、跨 MOD 迁移、损坏文件和常驻服务。语料由 [scripts/](../scripts/AGENTS.md) 下载，缺少时跳过。
- `facts/` 保存独立实现从真实 MOD 得出的摘要、数量和统计值，不含游戏资源。
- `reference/facts.py` 生成 `facts/`。BRF 按公开模板读取，DDS 由 Pillow 解码，不依赖本项目代码。
- [support/](support/AGENTS.md) 生成与游戏安装无关的临时 MOD 和 BRF。
- `agent.test.js` 验证剪贴板内容边界、各类只读参数、平台引用和手动选集重扫恢复。
- `meshes.test.js` 验证单击替换、Shift 连选与锚点、LOD 分件对应、原坐标、材质隔离与取消加载。
- `scene.test.js` 验证动作选择与插值、双人取景、蒙皮、部件点击和贴图通道。
- `textures.rs` 覆盖同名来源、序列帧定位、并行检查顺序、取消、缓存失效、逐块解码和无覆盖的原尺寸 PNG 导出。
- `transfer.rs` 验证 BRF 新建、跨包剪贴、冲突改名、历史与路径限制。
- `edits.rs` 校验写入确认、备份完整性、外部冲突和多步回退。
- `queries.rs` 验证 MCP 自动刷新和更新隔离，通过实际二进制校验通用 Skill、批量检查、同名分件与重名消歧、查询和失败退出码。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
