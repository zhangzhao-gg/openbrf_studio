# 支持更多游戏

[OpenBRF Studio](../README.md) · [Agent 与 CLI](cli.md) · **支持更多游戏**

OpenBRF Studio 目前只支持《骑马与砍杀：战团》。这份文档说明下一批游戏的接入顺序、以什么形式接入，以及动手前要先补齐的部分。库的版本和许可证于 2026-12-24 在 crates.io 与 GitHub 核对，除战团外没有用真实游戏文件验证。

## 顺序

| 序 | 游戏 | 依据 | 要做的事 |
| --- | --- | --- | --- |
| 1 | 骑砍 1（1.011） | BRF 解析已支持它的 36 字节顶点。[swconquest](https://github.com/swconquest/swconquest) 的公开仓库就是这种格式，可作测试语料 | 读取 `itemsfile version 2`、`troopsfile version 1` 和三列的动作头。用它抽出“游戏”这一层 |
| 2 | 求生之路 2 | [source-vpk](https://crates.io/crates/source-vpk)、[source-mdl](https://crates.io/crates/source-mdl)、[source-vtf](https://crates.io/crates/source-vtf) 0.7.0 均为 MIT 的 Rust 库 | 验证接口能否离开 BRF。没有护甲体系，试穿改为角色加武器 |
| 3 | 辐射 4、上古卷轴 5 SE | 数据表写明“角色、套装、护甲、模型、贴图”，与试穿和反查逐级对应 | 归档可用 [ba2](https://crates.io/crates/ba2)（0BSD）。NIF 的通用 Rust 库只有 GPL，需要自写子集或作为独立进程调用 |
| 4 | 全面战争（罗马 2 之后） | [rpfm_lib](https://crates.io/crates/rpfm_lib)（MIT）覆盖归档、数据表和模型 | 自写 `.anim` 关键帧解码 |
| 5 | 骑砍 2 Bannerlord | 用户重合最高 | TPAC 没有 Rust 库且随版本变化，部分贴图存放在未公开的 `.gtex` 中 |

- glTF 作为导出和对照格式，可在第 1、2 步之间加入。
- 星空、巫师 3、赛博朋克 2077、Unreal 和 Unity 等第 3 步完成后再评估。
- 不接入战地系列。[EA 用户协议](https://www.ea.com/legal/user-agreement)禁止提取数据，新作还有反作弊。

## 接入形式

自带的游戏支持写成编译期的 Rust 模块，由 Cargo 特性开关。需要复用 C# 工具或 GPL 代码时，用独立子进程加 JSON，许可证和崩溃都隔在进程外。出现第三方作者之后，再用 [wasmtime](https://crates.io/crates/wasmtime) 的组件接口开放插件。

不采用动态库：没有隔离，Rust 没有稳定 ABI，macOS 默认拒绝加载其他签名的库，[abi_stable](https://crates.io/crates/abi_stable) 自 2023 年 10 月起没有更新。

“管理一个游戏”和“解析一种格式”是两个接口。前者只有识别文件、目录、资源查找顺序和可写范围，可以是一份静态清单。后者把文件变成网格、材质、贴图、骨架和动作，与游戏无关。

几何和贴图以原始字节传递。块压缩贴图不解码，直接交给 GPU。

## 动手前要补齐

1. 贴图支持 BC4 至 BC7 和 DX10 扩展头。
2. 归档内文件的虚拟路径。现在的索引假定资源都是磁盘上的独立文件。
3. 资源编号带上来源游戏和归档，避免不同游戏的编号混用。
4. 仓库的许可证。它决定能否静态链接 GPL 库。
