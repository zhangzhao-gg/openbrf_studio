# src/
> L2 | 父级 [项目规范](../AGENTS.md)

- `lib.rs` 通过 Catalog 提供资源索引与依赖查询，常驻模式只加载明确指定的本体。
- `index.rs` 把资源包的解析结果存到系统缓存目录，按时间戳复用。
- `stamp.rs` 记录文件大小与时间，判断扫描后是否变化。
- `parallel.rs` 按输入顺序返回并行任务的结果。
- [viewport/](viewport/AGENTS.md) 装配场景并用 wgpu 绘制，供窗口和无窗口出图共用。
- `project.rs` 解析 module.ini，定位本体和 MOD 的数据目录。
- `brf.rs` 解析二进制记录、保留区段与记录边界与首帧包围盒，按需加载网格、顶点色和切线。
- [brf/](brf/AGENTS.md) 解析骨骼、蒙皮、动画轨道与网格形变，识别同包分件与 LOD。
- [transfer/](transfer/AGENTS.md) 生成资源操作计划、依赖映射并在确认后写入或回滚。
- [edit/](edit/AGENTS.md) 校验修改请求、计算修改计划并备份和恢复 MOD 文件。
- `smd.rs` 读写 SMD 文本，换算骨骼局部轴，从索引导出蒙皮模型和动画。
- `dds.rs` 按预览尺寸选择 DDS 层级并解码为 RGBA8。
- [dds/](dds/AGENTS.md) 解码非压缩、浮点和扩展名错配的图像。
- [resources/](resources/AGENTS.md) 索引贴图定义、序列帧及磁盘 DDS，共用引用关系、并行检查与索引内缓存。
- [update/](update/AGENTS.md) 启动检查、签名验证、确认与分平台安装，不读取项目。
- `main.rs` 分发交互启动和 CLI 命令，窗口打开期间持有更新锁，处理网格与角色启动参数，管理 JSON 输出和退出码。
- [cli/](cli/AGENTS.md) 面向用户和 Agent 的命令行查询。
- [window/](window/AGENTS.md) 桌面窗口，用 nsh 的原生控件浏览、试穿、编辑和迁移资源。
- [import/](import/AGENTS.md) 读取 GLB、glTF、FBX 和 SMD 的骨骼模型，换算成 BRF 约定并报告损失。
- [warband/](warband/AGENTS.md) 读取编译表，关联兵种、物品、皮肤、面部参数和模型。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
