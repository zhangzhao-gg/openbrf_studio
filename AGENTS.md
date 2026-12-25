# OpenBRF Studio 协作规范

为 MOD 作者和 Agent 重构 OpenBRF 的核心功能。Rust 核心库与命令行，wgpu 出图，桌面窗口由 Tauri 2 与 Three.js 承载。默认只读。游戏安装和 MOD 均是外部输入。

## 仓库地图

```text
openbrf-studio/
├── AGENTS.md           协作规范和全局导航
├── README.md           兵种预览、Agent 调用、下载和开发入口
├── docs/               英文介绍、操作指南、命令行参考和预览约定
│   ├── badges/         本地版本、平台、技术栈和 Agent 标签
│   └── images/         不含个人路径的桌面界面截图
├── .github/            三个平台的合并前检查，Windows 与 Ubuntu 发布构建
├── .cargo/             测试时停用解析结果的复用
├── .gitattributes      统一换行，标明二进制文件
├── .gitignore          排除构建目录、本地设置和游戏资源
├── benches/            真实 MOD 上的性能对照
├── scripts/            真实语料清单与下载脚本
├── rust-toolchain.toml Rust 工具链版本
├── Cargo.toml          Rust 包、桌面功能和发布配置
├── Cargo.lock          Rust 依赖版本
├── build.rs            桌面构建入口
├── tauri.conf.json     窗口、安全策略和打包参数
├── package.json        前端依赖和构建命令
├── package-lock.json   npm 依赖版本
├── icon.svg            应用图标源文件
├── icons/              macOS、Windows 和 Linux 图标
├── src/                文件解析、查询库、命令行和桌面通信
│   ├── brf/            网格分件、LOD、骨骼、权重、形变与动作轨道
│   ├── dds/            未压缩和特殊编码的图像解码
│   ├── cli/            检索、检查、交互预览和 PNG 出图参数
│   ├── transfer/       BRF 记录编辑、装备迁移、跨文件确认与撤销重做
│   ├── edit/           MOD 修改计划、校验、备份与回退
│   ├── desktop/        受控的本地 PNG 导出
│   ├── resources/      材质、贴图、引用和并行检查
│   ├── viewport/       场景装配、骨骼、镜头与 wgpu 渲染
│   └── warband/        编译表、装备组合与兵种面部参数
├── skills/             可复制、可安装的本地调用说明
│   └── openbrf-studio/ 单文件 Skill 和可选的 Codex 元数据
├── tests/              真实语料端到端测试，命令行、修改回退与场景回归测试
│   ├── facts/          独立实现得出的参照值
│   ├── reference/      生成参照值的脚本
│   └── support/        本地合成测试数据
└── ui/                 资源浏览器与三维视口
    ├── agent/          将当前选择和实际程序路径组合成可复制的 Agent 指令
    ├── meshes/         网格多选、同级分件、共享坐标合看与组合属性
    ├── resources/      材质、单帧与序列 DDS 浏览和资源诊断
    ├── scene/          角色装配、动画求值、取景与部件选择
    ├── transfer/       资源菜单、跨窗口选集、装备清单和写入确认
    └── workbench/      列表、检视、对比与时间轴
```

## 开发约定

- 在本仓库从最新 main 开短分支，独立提交，合并前核对改动。不要在父目录建立项目规范。
- 文件解析和来源判断放在 Rust 库，桌面与 CLI 共用查询。前端只接收资源 ID 和索引里的名称。
- 保留同名定义和来源，区分预览选择与引擎实际生效结果。本体始终只读。修改须先计划再确认，仅限 MOD 的 Resource、Textures 和新增包注册所需的 module.ini。剪切也检查源 MOD 引用。
- 不提交游戏文件、个人路径、私有样本或上游检出目录。测试优先使用 `scripts/corpus.sh` 下载的真实 MOD，预期值来自独立实现，不用本项目的输出当答案。
- 接口与目录变化同步更新使用文档和对应模块清单。更新 README 的版本或示例时，同步检查 [英文介绍、徽章与图片](docs/AGENTS.md)。
- 验证 Tauri 窗口前执行 `npm ci` 和 `npm run build`。执行下列检查并实测一个外部 MOD。

```sh
scripts/corpus.sh gekokujo undead-calradia
npm test
cargo fmt --check
cargo test --locked --no-default-features --features render
cargo test --locked --features custom-protocol
cargo clippy --locked --all-targets --features custom-protocol -- -D warnings
```

2026-12-25 发布 0.2.2，包含加速索引、MCP、无窗口出图与同名分件修复。

2026-12-25 合入 #1，保留独立更新流程。装备预览、整组选择和 Agent 出图保留同包同级的全部重名网格。

2026-12-25 MCP 只使用指定本体，限制常驻索引数量，服务运行期间阻止替换程序。

2026-12-24 render 改用无窗口的 wgpu 出图，新增 serve 常驻服务与批量查询。

2026-12-24 打开 MOD 时并行解析并复用上次结果，损坏的资源包单独报告。端到端测试改用公开的真实 MOD。

2026-12-24 预览版 0.2.0 同步跨 MOD 编辑、无试穿和深度检查。推送 release 分支时构建 Windows 和 Ubuntu，核对提交与摘要后和本机 macOS 包一同发布。

2026-12-24 深度检查并行解码，复用当前索引内未变化的成功记录。桌面显示进度并支持取消。

2026-12-24 增加资源编辑菜单、无试穿、跨 MOD 资源迁移、历史恢复与 Agent 入口。不写物品或兵种定义。

2026-12-24 建立只读查询库、JSON CLI 与桌面预览。

2026-12-24 补齐首帧空间范围、OpenBRF 视角、材质优先级和多通道着色。

2026-12-24 新增兵种与物品索引，保留编译表编号以区分同名对象。

2026-12-24 引入装备试穿、兵种对比、武器挂点和动作时间轴。

2026-12-24 提供面向 Agent 的查询、反查、检查与渲染命令。

2026-12-24 在桌面和 CLI 加入材质、贴图通道与模型变换的预览、确认、备份及多步回退。

2026-12-24 加入材质和贴图独立浏览、反向定位、诊断、分块纹理解码及原尺寸导出。

2026-12-24 实现兵种两组脸型、形变帧混合、并排共用相机和部件定位，补充场景与纹理通道测试。

2026-12-24 支持 BRF 多帧贴图、缺帧检测、单帧导出和反查，避免同一目录重复统计。

2026-12-24 支持同包同级分件合看和已有 LOD 切换。view 和 render 共用选集与场景。

2026-12-24 支持一键复制 Agent 当前选择、通用 Skill 和批量只读 inspect。会话路径仅出现在本机生成的选择说明中。

2026-12-24 网格列表采用行高亮。单击替换选集，Shift 连选，⌘ / Ctrl 增减。预览与 Agent 共用当前选集。

2026-12-24 README 用同一名兵种演示并排试穿和 Agent 查询。完整桌面、命令行和预览约定迁入 docs/。

## 版本更新

2026-12-25 新增 [src/update/](src/update/AGENTS.md)。桌面启动异步检查，Agent 先检查后征得同意。官网签名清单、Cargo 版本、安装包和变更说明一起核对。两款程序独立构建，修改更新模块时核对另一仓库同名目录。
