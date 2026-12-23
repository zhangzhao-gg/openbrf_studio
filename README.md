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

## 对照 OpenBRF 的预览约定

- 首帧中全部位置点参与包围盒计算，包括无三角面引用的位置。展开「空间范围」查看磁盘 XYZ 的尺寸、中心和上下界。点击「原点」显示真实偏移，坐标轴长 0.5。
- 普通视图把文件坐标变为 `(-X,Z,Y)`，头盔视图保留 `(X,Y,Z)`。默认视野角 60°，相机距离为包围盒对角线的 0.78 倍。武器侧视是额外的便捷取景。切换视图不修改网格。
- 位置和法线按原索引展开。纹理纵坐标翻转一次。使用顶点色、首张底色、法线、高光和常见的透明度标志。第二底色和环境贴图可单独检查。光照和特殊着色器仍为近似。
- 核心包依次查找 MOD 的 Data、Resource 和本体的 CommonRes，再按 module.ini 声明加载资源。材质在当前 BRF 内取首个不区分大小写的同名定义，跨包取最后一个精确匹配。额外的同名候选可手动选择。
- DDS 依次查找 MOD 的 Textures、本体的 Textures、当前 BRF 所在目录。额外支持本体 TexturesHD 兜底。预览不依赖游戏的 scan_module_textures 开关。
- 支持 DXT1、DXT3、DXT5 的首级 DDS，单边上限 8192，总像素上限 16,777,216。项目不含游戏资源。

格式参考 [BRF 文件资料](https://github.com/Swyter/mab-tools/blob/master/mab_brf_file.bt)。对照 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux/tree/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03) 的 saveLoad.cpp、brfMesh.cpp、glwidgets.cpp、iniData.cpp 和 brfMaterial.cpp 实现静态预览。尚未做 Windows 原程序逐像素比对。
