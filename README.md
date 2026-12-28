<h1 align="center"><img src="icon.svg" width="38" alt="" align="absmiddle"> OpenBRF Studio</h1>

<p align="center">
  <strong>为 MOD 作者和 Agent 重构 OpenBRF</strong><br>
  不用启动《骑马与砍杀：战团》，就能查看 MOD 的模型和贴图、给兵种试穿装备、在 MOD 之间迁移资源。<br>
  同一个程序也是命令行和 MCP 服务，Agent 可以直接查询和修改。
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/#download"><img src="docs/badges/preview.svg" alt="预览版 v0.3.2"></a>
  <a href="https://openbrfstudio.okethan.com/#download"><img src="docs/badges/desktop.svg" alt="Windows、macOS、Linux"></a>
  <a href="#本地开发"><img src="docs/badges/stack.svg" alt="Rust、nsh、wgpu"></a>
  <a href="docs/cli.md"><img src="docs/badges/agent.svg" alt="Agent Skill 和 JSON CLI"></a>
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/">官网</a> ·
  <a href="#下载"><strong>下载</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/#agent"><strong>Agent Skill</strong></a> ·
  <a href="docs/desktop.md">指南</a> ·
  <a href="docs/README.en.md">English</a>
</p>

[![OpenBRF Studio 兵种页。左侧是土佐护国队，右侧是御亲兵步兵，右栏显示穿戴清单，下方为动作时间轴。](docs/images/troops.webp)](docs/images/troops.webp)

<p align="center"><sub>《维新之岚》MOD · 土佐护国队与御亲兵步兵共用同一镜头和动作时间轴。</sub></p>

## 功能

| 功能 | 说明 |
| --- | --- |
| **兵种与装备** | 按兵种的库存试穿，换装、并排对比，拖动时间轴检查穿插 |
| **模型与贴图** | 查看 BRF 网格、LOD、材质和 DDS，从贴图反查用到它的材质、装备和兵种 |
| **跨 MOD 迁移** | 复制装备或动作，一并带上分件、LOD、材质、贴图和动画，也可以连同物品和兵种定义，或做成内容包分发 |
| **三维软件往返** | 蒙皮模型和动画导出为 SMD，在 Blender 或 3ds Max 中修改后导回 |
| **骨骼模型** | 导入带骨架的 GLB、glTF、FBX 或 SMD，在画面里查看骨骼、权重和受击范围，在时间轴上截取动作，之后可以重新导入。坦克和投石机可以拆成场景物件 |
| **资源检查** | 找出缺失的材质与贴图、损坏的资源包和进游戏会错位的头盔 |
| **安全修改** | 写入前预览差异，确认后备份再写，可以撤销。游戏本体始终只读 |

## 下载

| 平台 | 安装包 | 系统要求 |
| --- | --- | --- |
| Windows | [x64 ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-windows-x64.zip) | Windows 10 1809 或更新，显卡支持 Direct3D 12 |
| macOS | [Apple Silicon ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-macos-arm64.zip) | macOS 14 或更新，Apple 芯片 |
| Ubuntu | [x64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.2_amd64.deb) · [ARM64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.3.2_arm64.deb) | Ubuntu 24.04 或更新，显卡支持 Vulkan |

ZIP 解压后直接打开，不需要安装。[GitHub Releases](https://github.com/zhangzhao-gg/openbrf_studio/releases) 提供同样的安装包，可用 [SHA-256 校验文件](https://openbrfstudio.okethan.com/downloads/SHA256SUMS) 核对。

- 目前是预览版。界面跟随系统语言显示中文或英文，可在「⋯」的「语言」中切换。Windows 和 Linux 的安装包在构建环境中验证过命令行，桌面操作还没有在实机上完整测试。
- macOS 版没有经过 Apple 公证，首次打开被拦截时，在「系统设置 › 隐私与安全性」中允许。
- 安装包不含战团本体或 MOD 文件。桌面启动时会检查新版，[更新前都会询问](docs/cli.md#更新应用)。

## 预览兵种，试穿装备

1. **打开 MOD**　选择包含 `module.ini` 的目录。如果缺少本体资源，从右上角「⋯」打开「本体目录」并选择含 `CommonRes` 的游戏目录。
2. **选择兵种**　在「兵种」页输入中文名、英文名或内部 ID。点「详情」打开穿戴清单，选择任一部位，就能从库存或整个物品库试穿头盔、盔甲或武器。
3. **对比装备**　点画面下方的「对比」，换一件装备或选择另一个兵种。转动镜头，点「动作」展开时间轴并拖动，检查同一动作下的盔甲穿插和武器位置。

截图里拿的是施奈德步枪，御亲兵步兵的库存里还有一把夏普斯来福枪。点开「远程」就能换枪对比。试穿只影响预览。

兵种与装备需要 MOD 中的 `troops.txt` 和 `item_kinds1.txt`。脚本换装、随机外观和特殊着色器仍需在游戏内确认。

## 让 Agent 直接调用 OpenBRF Studio

选中兵种后点顶栏的 **「复制给 Agent」**，粘贴给能运行本机命令的助手，例如 Codex，再附上一句话。

> 这名兵种的军装有几个分件？哪些分件共用法线贴图？再查一下还有哪些兵种可能用到这张图。只检查，先别改文件。

图中的**御亲兵军装有 5 个分件**。OpenBRF Studio 查到主网格和 `.5` 分件共用 `pol_torso1_n.dds`。反查这张贴图，能找到 26 件相关装备和 34 个可能用到它的兵种。

<p align="center">
  <img src="docs/images/agent.png" width="560" alt="交给 Agent 面板。当前选择是御亲兵步兵，可复制当前选择与 Skill、只读命令或通用 Skill。">
</p>

- **交给本机 Agent**　桌面端会复制 Skill、程序和项目路径、当前选择及一条只读命令。无需导出 BRF 或上传游戏文件。粘贴前可点按钮旁的箭头检查内容。
- **连续查询**　Agent 通过 [MCP 常驻服务](docs/cli.md#常驻服务) 复用已加载的 MOD，批量查询兵种、装备和材质，也可以直接用 CLI。
- **分享给协作者**　使用不含个人路径的 [通用 Skill](skills/openbrf-studio/SKILL.md) 或 [下载 Skill 包](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill.zip)。接收方需要本机程序和对 MOD 的访问权限。
- **迁移和修改**　Agent 用 [transfer](docs/cli.md#跨-mod-资源迁移) 迁移装备和动作，用 edit 替换材质、调整贴图通道或变换网格。两者都先返回变更清单，你确认后才写入。

<details>
<summary><strong>在终端复现上面的查询</strong></summary>

将 `openbrf-studio` 加入 PATH，在《维新之岚》MOD 根目录运行。换用其他 MOD 时，请先查自己的兵种 ID，再按实际结果替换贴图名。

```sh
openbrf-studio --module . --json list troops 御亲兵步兵
openbrf-studio --module . --json troop trp_yuqinbing
openbrf-studio --module . --json uses texture pol_torso1_n.dds
```

第二条命令返回穿戴清单、模型分件与材质通道。第三条列出可能引用该贴图的材质、网格、物品和兵种。统计来自截图所用版本，未计入运行时脚本。

[查看完整 CLI 示例、PNG 导出与修改回退](docs/cli.md)

</details>

## 模型、材质与贴图

| [组合模型与 LOD](docs/desktop.md#组合模型和查看-lod) | [材质与 DDS 贴图](docs/desktop.md#材质和-dds-贴图) |
| --- | --- |
| [![按原始坐标组合三件铠甲网格](docs/images/armor.webp)](docs/images/armor.webp) | [![查看头盔材质的着色器、贴图通道与使用位置](docs/images/material.webp)](docs/images/material.webp) |
| 按住 <kbd>Shift</kbd> 连选，按 <kbd>G</kbd> 选整组。在同一视角切换已有 LOD，单击任一行回到单件。 | 从网格追到材质、贴图和来源包，也能从 DDS 反查使用位置，逐帧检查序列贴图。 |

## 文档

| 文档 | 内容 |
| --- | --- |
| [桌面指南](docs/desktop.md) | 系统要求、试穿、迁移、资源检查、修改与回退、快捷键 |
| [Agent 与 CLI](docs/cli.md) | 命令行、MCP 常驻服务、JSON 接口、更新流程 |
| [OpenBRF 预览约定](docs/rendering.md) | 坐标、取景、材质查找顺序和预览边界 |
| [支持更多游戏](docs/games.md) | 接入其他游戏的顺序和前置工作 |

## 本地开发

OpenBRF Studio 用 Rust 重写 OpenBRF 的核心读取与编辑功能，用 wgpu 绘制预览。桌面窗口由 [nsh](https://nsh.dev) 构建，使用系统原生控件，不含 WebView。窗口和命令行是同一个程序，共用解析、编辑和渲染代码。

准备稳定版 Rust。Linux 另需 `libgtk-4-dev` 和 `clang`。在仓库根目录启动窗口：

```sh
cargo run --release
```

测试使用公开的真实 MOD，先下载再运行。语料属于各自作者，只保存在本机的 `.local/corpus/`。

```sh
scripts/corpus.sh gekokujo undead-calradia
scripts/check.sh
OPENBRF_STUDIO_CACHE=target/index WARBAND_DIR="/path/to/MountBlade Warband" cargo bench --no-default-features --features render
```

`scripts/package.sh` 在当前系统打包并校验，结果放在 `dist/`。只需查询或检查时，可以 [只构建命令行](docs/cli.md#只构建命令行)。

欢迎通过 [Issues](https://github.com/zhangzhao-gg/openbrf_studio/issues) 反馈问题。请附系统与版本、复现步骤和预期结果，提交前隐去本机路径。参与开发可先阅读 [协作规范](AGENTS.md)。

感谢 OpenBRF 和 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux) 的贡献者为战团 MOD 开发和格式研究打下基础。OpenBRF Studio 是独立的社区项目，与 TaleWorlds 无隶属关系。

代码按 [MIT 许可证](LICENSE)发布，可以自由使用、修改和分发。截图里的游戏与 MOD 资源属于各自作者，不在许可范围内。
