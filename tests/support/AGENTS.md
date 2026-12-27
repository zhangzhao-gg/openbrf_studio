# tests/support/
> L2 | 父级 [测试地图](../AGENTS.md)

- `viewer.rs` 验证装备单独预览、试穿、标签跳转、专注模式、多选、筛选、LOD 和动作栏，可用 WARBAND_DIR 加载本体。
- `creature.rs` 用公开的骨骼模型验证导入与替换、头和手的骨骼、拆成零件、骨骼位置、动作区间、事件、受击范围和英文界面。模型由 `scripts/models.sh` 下载到 `.local/models/`，缺少时跳过。
- `merge.rs` 在两个真实 MOD 之间粘贴物品和兵种定义，验证改名、替换、内容包和 MOD 副本。
- `picture.rs` 设置 `OPENBRF_PICTURES` 后，把无界面窗口的当前画面写成 HTML，供核对布局。
- `module.rs` 复制真实 MOD、比较写入前后的全部文件，供导入与合并测试共用。
- `mod.rs` 用小端字节生成自定义名称与材质的多分件三角形，构造隔离的本体与 MOD。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
