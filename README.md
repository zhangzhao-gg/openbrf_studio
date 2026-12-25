<h1 align="center"><img src="icon.svg" width="38" alt="" align="absmiddle"> OpenBRF Studio</h1>

<p align="center">
  <strong>为 MOD 作者和 Agent 重构 OpenBRF</strong><br>
  不用启动《骑马与砍杀：战团》，就能给兵种试穿装备、并排对比动作。<br>
  选中一个兵种，Agent 就能查出每件装备的模型、材质和贴图。
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/#download"><img src="docs/badges/preview.svg" alt="预览版 v0.2.1"></a>
  <a href="https://openbrfstudio.okethan.com/#download"><img src="docs/badges/desktop.svg" alt="Windows、macOS、Linux"></a>
  <a href="#本地开发"><img src="docs/badges/stack.svg" alt="Rust、Tauri 2、Three.js"></a>
  <a href="docs/cli.md"><img src="docs/badges/agent.svg" alt="Agent Skill 和 JSON CLI"></a>
</p>

<p align="center">
  <a href="https://openbrfstudio.okethan.com/">官网</a> ·
  <a href="https://openbrfstudio.okethan.com/#download"><strong>下载</strong></a> ·
  <a href="https://openbrfstudio.okethan.com/#agent"><strong>Agent Skill</strong></a> ·
  <a href="docs/desktop.md">指南</a> ·
  <a href="docs/README.en.md">English</a>
</p>

[![OpenBRF Studio 兵种页。左侧是土佐护国队，右侧是御亲兵步兵，右栏显示穿戴清单，下方为动作时间轴。](docs/images/troops.webp)](docs/images/troops.webp)

<p align="center"><sub>《维新之岚》MOD · 土佐护国队与御亲兵步兵共用同一镜头和动作时间轴。</sub></p>

## 预览兵种，试穿装备

1. **打开 MOD**　选择包含 `module.ini` 的目录。如果缺少本体资源，点「本体目录」并选择含 `CommonRes` 的游戏目录。
2. **选择兵种**　在「兵种」页输入中文名、英文名或内部 ID。点穿戴清单里的 `+`，就能从整个物品库试穿头盔、盔甲或武器。
3. **对比装备**　点「固定对比」，换一件装备或选择另一个兵种。转动镜头，拖动时间轴，检查同一动作下的盔甲穿插和武器位置。

截图里拿的是施奈德步枪，御亲兵步兵的库存里还有一把夏普斯来福枪。展开「远程」就能换枪对比。试穿只影响预览。

兵种与装备需要 MOD 中的 `troops.txt` 和 `item_kinds1.txt`。脚本换装、随机外观和特殊着色器仍需在游戏内确认。

## 让 Agent 直接调用 Studio

选中兵种后点顶栏的 **「复制给 Agent」**，粘贴给能运行本机命令的助手，例如 Codex，再附上一句话。

> 这名兵种的军装有几个分件？哪些分件共用法线贴图？再查一下还有哪些兵种可能用到这张图。只检查，先别改文件。

图中的**御亲兵军装有 5 个分件**。Studio 查到主网格和 `.5` 分件共用 `pol_torso1_n.dds`。反查这张贴图，能找到 26 件相关装备和 34 个可能用到它的兵种。

<p align="center">
  <img src="docs/images/agent.png" width="560" alt="交给 Agent 面板。当前选择是御亲兵步兵，可复制当前选择与 Skill、只读命令或通用 Skill。">
</p>

- **交给本机 Agent**　桌面端会复制 Skill、程序和项目路径、当前选择及一条只读命令。无需导出 BRF 或上传游戏文件。粘贴前可点按钮旁的箭头检查内容。
- **连续查询**　源码版支持 [MCP 常驻服务](docs/cli.md#常驻服务)。Agent 可以复用已加载的 MOD，一次提交多条查询。官网下载的 v0.2.1 仍使用 CLI。
- **分享给协作者**　使用不含个人路径的 [通用 Skill](skills/openbrf-studio/SKILL.md) 或 [下载 Skill 包](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill.zip)。接收方需要本机程序和对 MOD 的访问权限。
- **迁移资源**　开发版支持在两个 Studio 窗口间完整复制装备，也可让 Agent 用 [transfer](docs/cli.md#跨-mod-资源迁移) 预览分件、已有 LOD、材质和贴图的变更。物品页可选「无试穿」。
- **确认修改**　Agent 可以替换已有材质引用、调整贴图通道或变换网格。先预览差异和受影响对象，确认后才写入并备份。游戏本体只读。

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

## 下载与文档

[下载预览版](https://openbrfstudio.okethan.com/#download) · [SHA-256 校验文件](https://openbrfstudio.okethan.com/downloads/SHA256SUMS) · [桌面指南](docs/desktop.md) · [Agent 与 CLI](docs/cli.md) · [OpenBRF 预览约定](docs/rendering.md) · [支持更多游戏](docs/games.md)

| 平台 | 安装包 | 验证范围 |
| --- | --- | --- |
| Windows | [x64 ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-windows-x64.zip) | 完整解压，需 WebView2。在 Windows 构建环境验证命令行，桌面交互待实机验证。 |
| macOS | [Apple Silicon ZIP](https://openbrfstudio.okethan.com/downloads/OpenBRF-Studio-macos-arm64.zip) | 已在 Apple 芯片 Mac 上试运行，尚未经过 Apple 公证。 |
| Ubuntu 24.04 | [x64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.2.1_amd64.deb) · [ARM64 DEB](https://openbrfstudio.okethan.com/downloads/openbrf-studio_0.2.1_arm64.deb) | 两个架构均在 Ubuntu 24.04 上构建并验证命令行。 |

桌面界面为简体中文。项目与安装包不含战团本体或 MOD 文件。

## 检查更新

从 v0.2.1 起，桌面启动时在后台检查新版。Agent 每次会话先运行 `openbrf-studio update check`，无需打开 MOD。发现新版时先告诉你版本和变化。你同意并退出应用后，Agent 才能用本次返回的 `confirmation_token` 运行 `openbrf-studio update install --confirm TOKEN`。确认只用一次。如果版本、说明或安装包有变化，就要重新确认。

更新只处理官网安装的程序。macOS 与 Windows 在原位置旁保留备份，Linux 通过系统授权安装 DEB。设置 `OPENBRF_NO_UPDATE_CHECK=1` 可跳过桌面启动检查。旧版没有更新命令时，复制官网最新提示词给 Agent 查版本。

## 本地开发

Studio 用 Rust 重写 OpenBRF 的核心读取与编辑功能，桌面端与命令行共用解析与编辑逻辑。桌面窗口使用 Tauri 2 和 Three.js，源码版的命令行使用 wgpu 无窗口导出 PNG。

准备稳定版 Rust、Node.js 22.12+、npm 和 [Tauri 开发依赖](https://v2.tauri.app/start/prerequisites/)，在仓库根目录执行以下命令。

```sh
npm ci
npm test
npm start
```

测试使用公开的真实 MOD，先下载再运行。语料属于各自作者，只保存在本机的 `.local/corpus/`。

```sh
scripts/corpus.sh gekokujo undead-calradia
cargo test --no-default-features --features render
OPENBRF_STUDIO_CACHE=target/index WARBAND_DIR="/path/to/MountBlade Warband" cargo bench --no-default-features --features render
```

`npm run desktop` 在当前系统打包。macOS 可用 `npm run desktop -- --bundles app` 生成 `target/release/bundle/macos/OpenBRF Studio.app`。只需查询或检查时，可以 [仅用 Rust 构建 CLI](docs/cli.md#只构建命令行)。

欢迎通过 [Issues](https://github.com/zhangzhao-gg/openbrf_studio/issues) 反馈问题。请附系统与版本、复现步骤和预期结果，提交前隐去本机路径。参与开发可先阅读 [协作规范](AGENTS.md)。

感谢 OpenBRF 和 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux) 的贡献者为战团 MOD 开发和格式研究打下基础。Studio 是独立的社区项目，与 TaleWorlds 无隶属关系。
