# OpenBRF Studio

面向《骑马与砍杀：战团》MOD 开发的桌面资源管理器。查看和修改模型、试穿装备、预览兵种并对比动作。Rust 负责 BRF、编译表和 DDS 解码。Tauri 2 使用系统 WebView，Three.js 通过 WebGL 2 绘制预览。命令行和桌面共用同一份解析逻辑。

## 打开 MOD

1. 点击「打开 MOD」，选择包含 `module.ini` 的目录。也可以在启动时传入 `--module`。
2. 程序会尝试从 `WARBAND_DIR`、MOD 的上两级目录及常见 Steam 路径定位本体。找不到时，点击「本体目录」选择包含 `CommonRes` 的游戏文件夹。
3. 左键旋转、右键平移、滚轮缩放、F 键重新取景。文件有变动时点击重新扫描。

### 交给 Agent

1. 在桌面选中网格、材质、贴图、装备或兵种，点击顶栏「复制给 Agent」。
2. 粘贴到能使用本机终端的 Agent 对话中，附上需求，例如「检查这些分件共用哪些材质，列出缺失贴图，先不写入」。首次调用只查询磁盘数据。无需手动导出 BRF 或上传游戏文件。
3. 核对返回的名称和来源。授权修改后，点击「重新扫描」。Studio 会按资源名和来源恢复能唯一匹配的选择。暂时的试穿、材质预览和镜头可能重置。

顶栏主按钮复制 Skill、本机程序位置、项目路径、当前选择和只读命令。内容只进入剪贴板，粘贴前请留意本地路径。点右侧小箭头可以预览、单独复制命令，或只复制不含路径的「通用 Skill」。未打开 MOD 时默认复制通用版。若系统拒绝访问剪贴板，面板会选中文字以便手动复制。

已有引用可以替换，模型可以变换。当前尚不能通过 CLI 新增外部模型、创建材质、导入新 DDS 或修改全部着色器参数。

### 兵种

需要已编译的 troops.txt 和 item_kinds1.txt。可用简中名称、英文名、内部 ID 或 `#编号` 搜索。阵营与皮肤来自 factions.txt、skins.txt，简中名称来自本 MOD 的 languages/cns。没有某张表时，其余可用资源仍能浏览。

- 下拉框从原库存中选装备，旁边的加号可以在整个物品库里试穿。箭头跳转到装备详情。金色标签表示兵种标记为必带的装备类型。
- 初始预览取各槽首件装备，优先显示远程武器。「换一套」对库存候选做可重复抽样，「还原」清除临时替换。实际游戏还会考虑脚本、概率和运行时状态。
- 如果兵种定义了两组不同的有效面部编码，可在「脸型 A」「脸型 B」之间切换。按皮肤表选择发型、胡须、发色与面部材质，使用头部网格的形变帧还原滑块。
- 点击「固定对比」，再选择另一名兵种或更换装备。左右视图共用相机、缩放和时间进度，保留各自的动作。切到侧面时也能分开查看。按 F 可根据当前姿态重新取景。
- 单击人物、武器或马匹上的部件，点击浮出的装备名或网格名可以跳到该资源。拾取依据当前姿势的三角面，透明贴图的空隙也可能命中。
- 时间轴可播放、暂停、拖动和切换变体。动作段来自 actions.txt，使用对应的 BRF 骨架、权重和动画轨道。有马匹时可切换骑乘，头盔、手套及武器通过骨骼挂点装配。

### 装备

按类型筛选，检查普通、背负、库存和飞行模型。可选择携带该物品的兵种试穿或切换基础体型。相同内部 ID 的物品仍按编译表编号区分。点击模型名进入资源页。

### 资源

在「模组」「本体」「全部」之间切换，按网格、材质或 BRF 名搜索。搜索后先预览首条结果，上下键浏览单件。

- 单击一行只显示该网格。按住 Shift 点另一行，按列表顺序选中两行之间的全部网格，包含首尾。松开 Shift 后组合仍然显示，再单击任意行就只显示这一件。重复点击同一行保持选中。
- ⌘ / Ctrl + 单击可增减不相邻的网格，⌘ / Ctrl + Shift 可追加一段。更换搜索词、来源或资源包会保留手动选择。如果起点已被筛掉，Shift 单击会从新行开始。点击「清空」移除选择。
- 「选整组」或列表中的 G 键选中同一 BRF、同一精度的所有数字分件。例如 `armor`、`armor.1`、`armor.10` 共用原始位置和尺寸，各自保留材质。遇到同包同级重号时，可用 Shift 连选或 ⌘ / Ctrl 逐项选择。
- 右栏汇总整体范围、顶点数和三角面数。单击画面中的部件或切换「当前分件」，可检查材质来源、通道和贴图。点「仅看当前」或在列表中按 Esc，回到单件编辑。合看不会合并或写入 BRF。
- 列表默认隐藏 LOD。「模型精度」能以相同镜头切换已有层级。整组选择跟随目标层级的实际分件，手选部分只切换对应编号，缺件时禁用该档。可以识别 `armor.lod2.1` 和 `armor.1.lod2`。跨模型或跨精度手选时保留原组合。
- 右侧可切换同名材质定义，点击缩略图查看贴图。使用所选网格的物品可从右侧反查。

- 切换到「材质」查看标志位、着色器、高光参数和各个贴图槽，再从「使用位置」跳到模型或兵种。
- 「贴图 / DDS」同时列出 BRF 定义和未被这些定义选中的独立文件。重名时注意区分定义来源和实际文件。可切换 RGBA、RGB、Alpha 及红绿蓝单通道。
- 多帧贴图可以在贴图页或材质通道下方播放、暂停与逐帧定位。帧号从 0 开始，当前文件名显示在底栏。缺帧时保留原编号并暂停。三维场景使用第 0 帧，平面预览速度仅供检查。
- 点击顶栏相机保存 PNG。三维视口导出当前角度与姿势，贴图按原尺寸导出当前帧解码后的 RGBA。单通道显示仅影响浏览，导出不会覆盖已有文件。
- 「资源检查」按类型列出模型引用、穿戴、缺包和贴图问题。深度检查还会逐个解码基础网格、DDS 主图和骨骼动画。点击条目可定位对应记录。

### 修改和回退

选择网格，点击「编辑资源」。可以更换材质、调整材质的单个贴图通道，或者对网格做缩放、旋转和平移。预览改动后，检查文件名、差异和可能受影响的网格、物品与兵种。点击「写入并备份」才会写回。点击「取消」或换一个网格会丢弃预览。

- 仅允许修改当前 MOD 的 Resource 目录内已加载的 BRF。原版 CommonRes 和 Data 均只读。替换材质改的是网格所在文件，替换贴图改的是材质所在文件，可能影响多个模型。
- 变换按磁盘坐标绕文件原点等比缩放、依次绕 XYZ 轴旋转、最后平移。基础帧和全部形变帧一起变换。碰撞体、骨骼、同名分件和 LOD 需要单独检查。
- 在「回退上次修改」中选中刚改动的包，核对差异，确认后恢复该包上一步的完整文件。按文件独立记录历史。外部工具修改内容后会拒绝旧确认与旧回退。
- 备份位于 `Resource/.openbrf-studio/<文件名>/<原件摘要>.bak`。备份保留完整原件，不自动清理。写入前校验原件，写入时使用同目录临时文件替换，不要同时用其他工具保存同一 BRF。该功能只管理本机历史，团队共享请使用版本控制。

### 预览边界

角色预览近似还原外观。身体、衣物按基础形变帧与蒙皮装配，武器和随身装备采用挂点近似。两组脸型之间的随机组合、年龄纹理、装备修饰、动作混合、战场 AI、特殊着色器与脚本换装仍未完整模拟。缺失材质会显示预览提示。最终效果需在战团中确认。

## 本地构建

桌面版需要稳定版 Rust、Node.js 22.12+、npm 及对应平台的 [Tauri 开发依赖](https://v2.tauri.app/start/prerequisites/)。在仓库根目录执行

```sh
npm ci
npm test
npm start
```

`npm run desktop` 在当前系统上打包。macOS 只构建应用时可用 `npm run desktop -- --bundles app`，输出位于 `target/release/bundle/macos/`。已在 macOS Apple Silicon 本机和 Ubuntu 24.04 ARM64 虚拟机试运行。Linux x64 在 QEMU 用户态模拟环境验证了扫描与简单渲染，Windows x64 通过交叉编译，尚未在 Windows 实机试运行。

## 给脚本和 Agent

通用 [SKILL.md](skills/openbrf-studio/SKILL.md) 和桌面内置版本来自同一份文件。可以将 `skills/openbrf-studio` 安装到 Agent 的技能目录，或用 `openbrf-studio --skill` 输出完整正文。安装 Skill 只提供调用规范，仍需本机可执行文件和 MOD 访问权限。

查询和检查只需 Rust。将下列路径和网格名换成本机资源。

```sh
cargo build --release --locked --no-default-features
./target/release/openbrf-studio scan --module "/path/to/mod" --game "/path/to/warband" --json
./target/release/openbrf-studio trace mesh_name --module "/path/to/mod" --json
```

以下示例假设 `openbrf-studio` 在 PATH 内，`$MOD` 指向 MOD 目录。先查列表，按结果替换示例名称和编号。

```sh
openbrf-studio --module "$MOD" list troops --json
openbrf-studio --module "$MOD" list items sword --json
openbrf-studio --module "$MOD" troop 42 --seed 7 --set head=18 --set horse=none --json
openbrf-studio --module "$MOD" item 18 --wearer 42 --json
openbrf-studio --module "$MOD" inspect --mesh '#42' --mesh '#43' --json
openbrf-studio --module "$MOD" inspect --mesh armor.2 --group --json
openbrf-studio --module "$MOD" geometry triangle --archive example.brf --frame 0 --json
openbrf-studio --module "$MOD" list textures cloth --json
openbrf-studio --module "$MOD" texture cloth.dds --out cloth.png --json
openbrf-studio --module "$MOD" texture waterbump --frame 3 --out frame3.png --json
openbrf-studio --module "$MOD" uses texture cloth.dds --json
openbrf-studio --module "$MOD" check --deep --json
```

- `list` 支持 `troops`、`items`、`meshes`、`materials`、`textures`、`actions` 和 `animations`。可加文本过滤或 `'#42'` 精确查询。物品和兵种按编译表编号定位，网格编号只在当前索引有效。
- `troop` 和 `item` 接受名称、内部 ID 或编号，重名时请用编号。`outfit.parts`、`references` 和 `materials` 按同一下标关联。`--face 0` 或 `--face 1` 选择第一组或第二组脸型。`--hand` 取 `auto`、`melee`、`ranged` 或 `none`。`--set` 可重复，支持 head、body、hands、feet、melee、ranged、ammo、shield、horse。
- `inspect` 只读返回选定网格的编号、来源、包围盒、材质候选及贴图文件，保留输入顺序并按编号去重。支持 `--group` 和 `--archive`。`list materials` 同时提供着色器、标志位和高光参数。
- `geometry` 提供展开后的 XYZ、法线、颜色、切线、UV、权重与三角形索引。UV 已翻转 V。`--frame` 取形变帧序号，0 表示基础网格。`trace.mesh.times` 列出附加帧时间。
- `uses` 支持 `mesh`、`material`、`texture`、`item`。返回可能引用该资源的网格、物品和兵种。同名定义会扩大范围，脚本动态引用不计入。
- `texture` 返回文件格式、首层尺寸与层级数。`--out` 可将主图导出 PNG。同名文件通过 `list textures` 的 `index` 选择，如 `texture '#42'`。`--frame` 选择贴图序列中的帧，默认 0。返回的 `index` 指向定义，`selected_index` 指向选定图像。`list textures` 的 `frames` 按原顺序列出图像编号，缺失位置为 `null`。该命令可在无桌面环境下运行。
- `check` 返回缺包、装备、贴图和引用统计。`--deep` 额外解码全部基础网格、贴图主图与骨骼动画。检查成功时即使有提示也返回 0，请检查 `issues`、`warnings`、`missing_packages` 等字段。空网格和未解析材质可能来自占位记录。
- `scan` 返回资源包及其来源、数量统计和缺包清单。缺包会列入 `missing`，不阻止其余资源的索引。
- `trace` 按网格全名匹配，忽略 ASCII 大小写，返回所有匹配的网格、材质候选及对应的贴图通道。`file` 为空表示没有匹配到文件。
- 省略 `--json` 可读文本。查询成功退出码为 0。运行时失败退出码为 1，JSON 模式下错误写入标准错误流。参数用法错误退出码为 2。

### 脚本修改

先在 MOD 副本上执行。以下命令不带 `--apply`，只输出计划。`archive` 用文件名，网格和材质用包内唯一全名。确认 `difference`、`impact` 和修改前后的摘要，再在**同一条命令**后加 `--apply "<token>"`。确认成功后 `applied` 为 true。不要在没有审阅计划时自动确认。`revert` 也需要预览与确认。

```sh
openbrf-studio --module "$MOD" edit --archive example.brf assign --mesh triangle --to deep_blue --json
openbrf-studio --module "$MOD" edit --archive example.brf retexture --material red --slot normal --to cloth_n.dds --json
openbrf-studio --module "$MOD" edit --archive example.brf transform --mesh triangle --scale 1.02 --rotate 0,0,15 --offset 0,0,-0.1 --json
openbrf-studio --module "$MOD" edit --archive example.brf revert --json
```

新引用名称限 1 至 255 字节的可打印 ASCII，不允许路径。材质须能解析到已加载定义，贴图须能找到 DDS 或指定 `none` 清空。`--slot` 支持 `diffuse`、`diffuse2`、`normal`、`environment`、`specular`。变换使用度数和正的缩放比例。

### 打开选定网格或生成预览图

桌面版的 `view` 直接打开交互窗口，`render` 导出 PNG。两条命令均支持重复传入 `--mesh`，也可以用 `--group` 将指定网格扩展到同包同级的整组。可加 `--archive` 指定资源包。同一编号仅保留一次，导出结果的 `meshes` 列出请求的编号。

```sh
openbrf-studio --module "$MOD" view --mesh armor.1 --group
openbrf-studio --module "$MOD" render --mesh armor --mesh armor.1 --out pair-mesh.png --json
openbrf-studio --module "$MOD" render --mesh armor.lod2 --group --out lod2.png --json
```

`render` 使用桌面版的同一套 WebGL 渲染器。需要桌面会话与 WebGL 2，纯命令行构建不包含此命令。

```sh
openbrf-studio --module "$MOD" render --troop 42 --compare 43 --width 1400 --height 900 --out pair.png --json
openbrf-studio --module "$MOD" render --item 18 --wearer 42 --angle -30 --transparent --out kit.png --json
openbrf-studio --module "$MOD" render --mesh triangle --mode wire --out mesh.png --json
```

`--action` 接受 actions.txt 的动作名或 `bind`，`--variant` 从 0 开始，省略时选首个时长为正且匹配骨架的变体。缺少默认动作时会尝试站立或绑定姿势并给出提示。`--phase` 是 0 至 1 的进度。`--mounted` 要求有马匹。宽高各为 128 至 4096 像素，角度单位为度。输出目录须已存在，拒绝覆盖已有文件。检查返回的 `warnings` 确认是否缺少部件或贴图。

## 对照 OpenBRF 的预览约定

- 首帧中全部位置点参与包围盒计算，包括无三角面引用的位置。展开「空间范围」查看磁盘 XYZ 的尺寸、中心和上下界。点击「原点」显示真实偏移，坐标轴长 0.5。
- 普通视图把文件坐标变为 `(-X,Z,Y)`，头盔视图保留 `(X,Y,Z)`。默认视野角 60°，单件相机距离为包围盒对角线的 0.78 倍。多件按整组顶点与视口比例统一取景。武器侧视是额外的便捷取景。切换视图不修改网格。
- 位置和法线按原索引展开。纹理纵坐标翻转一次。使用顶点色、首张底色、法线、高光和常见的透明度标志。第二底色和环境贴图可单独检查。光照和特殊着色器仍为近似。
- 核心包依次查找 MOD 的 Data、Resource 和本体的 CommonRes，再按 module.ini 声明加载资源。材质在当前 BRF 内取首个不区分大小写的同名定义，跨包取最后一个精确匹配。额外的同名候选可手动选择。
- DDS 依次查找 MOD 的 Textures、本体的 Textures、当前 BRF 所在目录。额外支持本体 TexturesHD 兜底。预览不依赖游戏的 scan_module_textures 开关。
- [OpenBRF Redux 的 Compute LODs](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/main_ImpExp.cpp#L36-L117) 从原模分别减面。[默认选项](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/askLodOptionsDialog.cpp#L45-L56) 勾选四级，保留面数目标依次为 50%、25%、12.5%、6.25%。Studio 读取并切换已有层级，暂未实现生成低模。
- 按 [OpenBRF 的 brfTexture.cpp](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/brfTexture.cpp#L37-L49) 解读序列标志。帧数为 `((flags >> 24) & 15) * 4`，依次匹配 `名称_0.dds`、`名称_1.dds` 等。只有全部帧都能定位的序列才可用作新的材质引用。
- 支持 DXT1、DXT3、DXT5、常见未压缩 RGB、灰度 DDS 和 G16R16F，兼容扩展名为 DDS 的 JPEG。DDS 首层边长上限 8192。大图逐块解码，视口上限 4096，人物或超过 32 件的组合上限 512，优先选用已有 mip 层。浮点数据按 0 至 1 显示，PNG 为每通道 8 位，立方体贴图仅读首面。项目不含游戏资源。
- 文件格式参考微软的 [DDS 像素格式](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-pixelformat)、[行宽与压缩块](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dx-graphics-dds-pguide)和 [Direct3D 9 格式枚举](https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dformat)。

格式参考 [BRF 文件资料](https://github.com/Swyter/mab-tools/blob/master/mab_brf_file.bt)。对照 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux/tree/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03) 的 saveLoad.cpp、brfMesh.cpp、glwidgets.cpp、iniData.cpp 和 brfMaterial.cpp 实现静态预览。骨骼和携带位置参考同一版本的 brfSkeleton.cpp、brfAnimation.cpp 和 carry_positions.txt，面部编码参考 [Swyter 的格式研究](https://gist.github.com/Swyter/0b03cdae54886afc5ff2e51f3d8f1223) 和 [Facegen 参数说明](https://commando.com.ua/mb/minimods/2969-facegen.html)。尚未做 Windows 原程序逐像素比对。
