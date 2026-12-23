# src/
> L2 | 父级 [项目规范](../AGENTS.md)

- `lib.rs` 通过 Catalog 提供统一的资源索引与依赖查询。
- `project.rs` 解析 module.ini，定位本体和 MOD 的数据目录。
- `brf.rs` 解析二进制记录与首帧包围盒，按需加载网格、顶点色和切线。
- `dds.rs` 将压缩 DDS 的首级纹理解码为 RGBA8。
- `main.rs` 分发桌面启动和 CLI 命令，管理 JSON 输出和退出码。
- `desktop.rs` 管理桌面会话，向 WebView 暴露只读查询。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
