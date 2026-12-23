# OpenBRF Studio

面向《骑马与砍杀：战团》MOD 开发的桌面资源浏览器。Rust 负责 BRF 索引、材质查找和 DDS 解码。Tauri 2 使用系统 WebView，Three.js 通过 WebGL 2 绘制预览。命令行和桌面共用同一份解析逻辑。

## 打开 MOD

1. 点击「打开 MOD」，选择包含 `module.ini` 的目录。也可以在启动时传入 `--module`。
2. 程序会尝试从 `WARBAND_DIR`、MOD 的上两级目录及常见 Steam 路径定位本体。找不到时，点击「本体目录」选择包含 `CommonRes` 的游戏文件夹。
3. 在「模组」「本体」「全部」之间切换，按网格名、材质名或 BRF 文件名搜索。默认隐藏 LOD，左侧列表支持上下键。
4. 左键旋转、右键平移、滚轮缩放、F 键重新取景。右侧可切换同名材质定义，点击缩略图查看贴图。文件有变动时点击重新扫描。

## 本地构建

桌面版需要稳定版 Rust、Node.js 22.12+、npm 及对应平台的 [Tauri 开发依赖](https://v2.tauri.app/start/prerequisites/)。在仓库根目录执行

```sh
npm ci
npm start
```

`npm run desktop` 在当前系统上打包。macOS 只构建应用时可用 `npm run desktop -- --bundles app`，输出位于 `target/release/bundle/macos/`。目前已在 macOS Apple Silicon 上验证，Windows 和 Linux 尚待实机验证。

## 给脚本和 Agent

只用命令行时仅需 Rust。将下列路径和网格名换成本机资源。

```sh
cargo build --release --locked --no-default-features
./target/release/openbrf-studio scan --module "/path/to/mod" --game "/path/to/warband" --json
./target/release/openbrf-studio trace mesh_name --module "/path/to/mod" --json
```

- `scan` 返回资源包及其来源、数量统计和缺包清单。缺包会列入 `missing`，不阻止其余资源的索引。
- `trace` 按网格全名匹配，忽略 ASCII 大小写，返回所有匹配的网格、材质候选及对应的贴图通道。`file` 为空表示没有匹配到文件。
- 省略 `--json` 可读文本。查询成功退出码为 0。运行时失败退出码为 1，JSON 模式下错误写入标准错误流。参数用法错误退出码为 2。

## 范围与限制

- 首版只读，支持静态网格、白模、线框和第一张底色贴图。支持 DXT1、DXT3、DXT5 的首级 DDS，单边上限 8192，总像素上限 16,777,216。其余贴图通道用于检查，暂未模拟游戏着色器、骨骼动画和形变。
- 先查找核心包，再按 `module.ini` 的声明顺序读取本体和 MOD 的资源包。材质默认展示首个候选，保留同名来源供核对。该顺序不保证等同于游戏运行时的最终选择。
- 本体同名贴图优先用 `Textures`，缺失时查 `TexturesHD`。启用 `scan_module_textures = 1` 后，MOD 的同名贴图优先。
- 项目不含游戏资源。格式和加载规则参考 [BRF 文件格式资料](https://github.com/Swyter/mab-tools/blob/master/mab_brf_file.bt) 与 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux)。
