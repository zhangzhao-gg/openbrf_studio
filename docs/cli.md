# Agent 与 CLI

[OpenBRF Studio](../README.md) · [桌面指南](desktop.md) · **Agent 与 CLI** · [预览约定](rendering.md)

通用 [SKILL.md](../skills/openbrf-studio/SKILL.md) 和桌面内置版本来自同一份文件。可以将 `skills/openbrf-studio` 安装到 Agent 的技能目录，或用 `openbrf-studio --skill` 输出完整正文。安装 Skill 只提供调用规范，仍需本机可执行文件和 MOD 访问权限。

## 从选中的兵种开始

1. 选中兵种，点击「复制给 Agent」，把内容粘贴给可以使用本机终端的助手。附带的命令可直接运行，应用不需要常驻后台。
2. 先核对 `selection`，按槽查看 `equipment`。沿 `outfit.parts` 的下标读取 `references` 和 `materials`，可追到网格、来源包和各通道的实际文件。
3. 用 `uses texture` 反查共享贴图。区分当前穿戴的装备和所有可能引用它的兵种。涉及写入时，先生成修改计划，核对影响范围，得到用户授权后再确认。

要看库存中没有穿出来的装备，读取 `troop.inventory` 中的编号，用 `list items '#编号'` 查具体物品。`outfit.choices` 给出各穿戴槽的候选项，`equipment` 只描述当前这套搭配。库存可能包含重复编号，汇总资源时去重，描述库存时保留原顺序和次数。

下面的命令在《维新之岚》MOD 根目录执行。换用自己的 MOD 时，先从第一条命令的结果里选一个兵种 ID，再按实际材质替换贴图名。

```sh
openbrf-studio --module . --json list troops
openbrf-studio --module . --json troop trp_yuqinbing
openbrf-studio --module . --json list items '#970'
openbrf-studio --module . --json troop trp_yuqinbing --set ranged=970
openbrf-studio --module . --json uses texture pol_torso1_n.dds
```

这里的 `970` 是示例 MOD 的夏普斯来福枪编号。`--set` 仅在本次查询中试穿，并不修改库存。用 `view --troop 42` 或 `view --item 18` 可在新窗口定位兵种或物品。`item` 和 `render --item` 的 `--wearer none` 单看模型，`--wearer base` 看基础体型。桌面窗口的 `view --item` 默认单看装备。命令行查询和渲染保留原有默认值，只有其他类物品默认单看模型。

## 跨 MOD 资源迁移

以 `--module` 指定目标，来源另传 `source`。先查 `transfer --help` 确认安装版本支持该命令。下面的请求新建资源包，仅预览来源兵种中的两件装备。替换真实路径和编号。

```sh
openbrf-studio --module "$TARGET" --json transfer --request '{"op":"full","source":"/source/mod","archive":"studio_kit.brf","create":true,"pick":{"troop":42,"items":[18,19]}}'
openbrf-studio --module "$TARGET" --json transfer --request '{"op":"action","source":"/source/mod","archive":"studio_motions.brf","create":true,"pick":{"actions":[12,13]}}'
openbrf-studio --module "$TARGET" --json transfer --request '{"op":"undo"}'
```

`action` 迁移动作，编号来自来源 MOD 的 `list actions`。目标的同名动作在原位替换，新动作加在 `actions.txt` 末尾，其余动作的顺序号不变，脚本里的引用不会错位。动作引用的动画一并写入资源包，内容相同时复用，同名不同内容时改名。骑砍 1 和战团格式的动作表可以互转，标志含义可能不同，需进游戏核对。目标由模块系统编译时，还要同步修改 `module_animations.py`，否则下次编译会覆盖。

- 省略 `source` 时在当前目录操作。`source_game` 指定来源游戏目录。`archive` 为文件名，已有包省略 `create`。`pick` 的 `meshes`、`textures`、`materials`、`items`、`actions` 使用查询结果里的数字索引数组。`troop` 是单个数字索引，没有非空 `items` 时选择整个库存。
- `full` 按依赖迁移，`copy` 复制记录，`cut` 剪切记录，`duplicate` 在当前 MOD 创建副本。`rename` 接收 `name` 新名称，`delete` 移除记录。`new` 新建 BRF，`warband` 默认为 true。`save_as` 以 `name` 指定原 BRF，副本不自动注册。
- `dds` 接受 `file` 和可选的 `name`。`obj` 导入单材质静态三角面或四边面，传 `file`、`name` 和 `material`。`smd` 导入带骨骼权重的模型或动画，传 `file` 和 `name`，可选 `material` 统一材质、`skeleton` 指定骨架。`material` 创建材质，`update` 按 `pick.materials` 更新。字段见 [Skill](../skills/openbrf-studio/SKILL.md)。
- 核实 `files`、`mapping`、`warnings` 和 `items`。在原命令追加 `--apply "<token>"` 才会写入。`undo` 和 `redo` 也需要确认，跨 MOD 剪切历史需带上原 `source`。写入范围为 MOD 内 BRF、DDS、新包注册，以及 `action` 改写的 `actions.txt`。物品与兵种的定义用 [`merge`](#把物品和兵种合并进另一个-mod) 搬。

## 导入带骨骼的模型

`import` 把 GLB、glTF、FBX 或 SMD 变成能在游戏里活动的内容：骨架、模型、贴图、动画、动作表和受击范围一次写好，不需要原版骨架。没有 `--apply` 时只返回计划和检查结果。

```sh
openbrf-studio --module "$MOD" --game "$GAME" --json import Fox.glb --name fox --height 1.2 --race --mount itm_saddle_horse
openbrf-studio --module "$MOD" --game "$GAME" --json import soldier.fbx --name soldier --turn 180 --race
openbrf-studio --module "$MOD" --game "$GAME" --json import tank.glb --name tank --height 3 --machine
```

| 参数 | 作用 |
|---|---|
| `--height`、`--scale` | 初始姿势的高度（米）或倍率，二选一 |
| `--turn` | 绕竖直轴转动的度数。模型要面朝前方，没有朝前时 `warnings` 会说还要转多少 |
| `--clip` | 只导入指定的动画，可重复 |
| `--in-place` | 去掉走跑动作里的水平前进，由游戏移动人物 |
| `--reduce` | 骨骼超过上限时，把影响最小的末端骨骼并入父骨骼 |
| `--max-bones` | 骨骼上限，32 到 255，默认 64。超过 64 根的骨架要在装有[limits 插件](https://github.com/Fldicoahkiin/warband-plugin-loader/blob/main/docs/zh-CN/limits.md)（随插件加载器 1.1 提供）的游戏里才能用，没有装时引擎报 `Too many bones in mesh` 后退出 |
| `--race` | 登记成新种族，写入 `skins.txt` |
| `--mount ITEM` | 登记成新坐骑，属性复制自一件现有坐骑。`--seat` 指定背高，骑手的动作会按它调整 |
| `--head`、`--left-hand`、`--right-hand` | 哪根骨骼是头和手，用来挂头盔和武器。省略时按名称猜，结果在 `report.grips` |
| `--machine` | 拆成硬零件，做成一组带碰撞的场景物件，适合坦克、投石机和机关 |
| `--material`、`--shader` | 使用已有材质，或指定新材质的着色器 |
| `--replace` | 替换上次用同一名称导入的内容，动作、种族和物品的编号不变。没有写的参数沿用上次的设置，写了 `--settings` 时以文件为准 |
| `--settings` | JSON 设置文件，见下文 |

- 贴图可以是 PNG、JPEG、WebP 或 DDS。glTF 支持用整数保存的顶点（`KHR_mesh_quantization`）、旧式材质（`KHR_materials_pbrSpecularGlossiness`）、贴图变换（`KHR_texture_transform`）和 `EXT_texture_webp`。其他格式的贴图用纯色代替，`warnings` 会列出。
- 用 Draco、meshopt 或 Basis Universal（KTX2）压缩的 GLB 读不了。在 Blender 里打开它，重新导出 GLB，不要勾选压缩。meshopt 需要 Blender 5.2 以上，Basis Universal 需要 5.3 以上。
- 动作靠骨骼或会动的零件带动。只改变形变的动画不导入，没有骨架又只有这种动画的模型要先在 Blender 里绑上骨架。
- 头要挂在 9 号骨骼上，本身就是根骨骼的头不能当作头盔的挂点，这时 `grips.head` 为空，可以用 `--head` 指定别的骨骼。
- 骨骼只能转动。原动画用位移或缩放带动的部分会有误差，`report.clips` 里的 `error_cm` 是每段动画皮肤最多偏离多少厘米，`error_bone` 指出在哪根骨骼附近。IK 控制骨会自动去掉，靠它带动的手脚改挂到相邻的骨骼。
- 登记成种族或坐骑时，骨骼按引擎写死的编号重新排列：9 号是头，14 和 19 号是左右手拿的东西，0 到 6 号是下半身。种族至少 20 根，坐骑至少 23 根，不够时自动补上不带皮肤的骨骼。
- 外来骨架只能用于 [WSE2](https://www.wse2.com) 1.1.5.7 以上。生物的动作、事件和攻击由游戏里的插件驱动，需要另装[插件加载器](https://github.com/Fldicoahkiin/warband-plugin-loader)，它读取这里写出的 `lua/creatures/<名称>.lua` 和 `lua/machines/<名称>.lua`。

`--settings` 可以把一段动画切成几个动作，加事件，调整受击范围：

```json
{
  "options": {"height": 1.2},
  "race": true,
  "actions": [
    {"name": "fox_walk", "clip": "Walk", "cyclic": true},
    {"name": "fox_bite", "clip": "Survey", "start": 10, "end": 28, "seconds": 0.6, "events": [{"name": "bite", "frame": 20}]}
  ],
  "uses": {"walk": "fox_walk", "attack": "fox_bite"},
  "bodies": {"b_Head_05": {"from": [0.1, 0, 0], "to": [0.3, 0, 0], "radius": 0.12}, "b_Tail03_014": null}
}
```

`actions` 省略时每段动画各成一个动作。`uses` 说明站、走、跑、跳、攻击、受击和死亡各用哪个动作，省略时按名称猜，例如 `fox_bite` 是攻击，`robot_idle` 是站立。

用途决定动作的标志：站和走跑会循环，优先级是 0，引擎才能边移动边播放；攻击用原版挥砍的优先级，引擎的 AI 和玩家的攻击键会直接用它出手；受击和死亡播放时人物停在原地。这三种只播一遍。走和跑不写 `seconds` 时步子的快慢跟着移动速度，写了就固定成这个时长。需要别的标志时在动作里写 `flags`、`master`、`sequence`，含义见模块系统的 `header_animations.py`。

`bodies` 的值为 `null` 表示这根骨骼不受击。

已有的动作和受击范围也能单独修改，不需要重新导入：

```sh
openbrf-studio --module "$MOD" --json transfer --request '{"op":"acts","import":{"actions":[{"name":"walk_forward","seconds":0.9}]}}'
openbrf-studio --module "$MOD" --json transfer --request '{"op":"bodies","skeleton":"skel_human","import":{"bodies":{"head":{"from":[0,0.05,0],"to":[0,0.2,0],"radius":0.12}}}}'
```

## 把物品和兵种合并进另一个 MOD

`merge` 连同定义一起搬：物品属性、触发器、兵种装备和能力写进目标编译表的末尾，模型、材质和贴图一并复制，触发器里引用的声音、粒子、场景物件等按名称换成目标 MOD 的编号。

```sh
openbrf-studio --module "$TARGET" --game "$GAME" --json merge --from "$SOURCE" --item itm_sword_viking_1 --troop trp_nord_huscarl
openbrf-studio --module "$SOURCE" --game "$GAME" --json pack --out ./viking-kit --name viking-kit --license CC-BY-4.0 --item itm_sword_viking_1
openbrf-studio --module "$TARGET" --game "$GAME" --json merge --from ./viking-kit
openbrf-studio --module "$MOD" --json clone --out "$GAME/Modules/MyCopy"
```

- 目标已有同名而内容不同的物品或兵种时，新的会改名后加在末尾。`--replace` 在原位换成来源的版本，编号不变。同一个来源重复合并不会多加一份。
- 触发器用到目标没有的脚本、声音等资源，或用到全局变量、队伍、地图图标和音乐时，这个触发器不带上，`warnings` 会列出名称。兵种的种族和阵营按名称对应，目标没有时改用第一个。
- 来源是骑砍 1 格式的模型时自动换成战团格式。
- `pack` 生成可以单独分发的内容包，只带用得到的文件和各语言的名称。分发前请确认来源作者允许，`--license` 写进 `pack.json`。
- `clone` 复制整个 MOD，在副本上合并，原来的 MOD 不受影响。
- 新内容加在表尾，按固定编号区间查找物品的脚本（例如商店进货）看不到它。由模块系统编译的 MOD 重新编译后会丢失，需要重新合并。
- 已有的存档可以继续使用。去掉或撤销合并、导入以后，添加期间存的档读不了，引擎会报 `Number of item kinds in file` 后退出，装回同样的内容才能读。

## 常驻服务

连续查询时，让 Agent 通过 [MCP](https://modelcontextprotocol.io) 连接常驻的 OpenBRF Studio。从 v0.2.2 起，官网安装包已包含 `serve` 命令。首次查询时打开 MOD，后续查询复用索引。

```sh
claude mcp add openbrf-studio -- openbrf-studio --module "$MOD" --game "$GAME" serve
```

其他客户端填写同样的命令和参数。服务提供两个工具，参数都是 `args`，内容与命令行的子命令相同。

- `query` 执行只读命令，包括不带 `--apply` 的 `edit` 和 `transfer` 计划。
- `write` 执行带 `--apply` 或 `--out` 的命令。写入 MOD 仍需先用 `query` 取得计划，由用户确认后携带其中的 `token`。

用 `batch` 代替 `args` 可以一次提交多条命令，结果按顺序返回，单条失败不影响其余。适合逐件核对整套装备或一批贴图。

```json
{"batch": [["troop", "42"], ["uses", "texture", "cloth.dds"], ["inspect", "--mesh", "#120"]]}
```

- 最多保留最近使用的 4 个 MOD 索引。资源包、配置、文本表或资源目录有变化时，下一次查询或下一批请求会重新读取。
- 服务通过 `--game` 显式加载本体，只读使用，不自动查找 Steam。默认只允许在 `--module` 目录下操作，导出 PNG 使用绝对路径。跨 MOD 迁移的来源用 `serve --allow "$SOURCE"` 放行，可重复。`module` 参数可切换到已放行的其他 MOD。
- 同时支持 MCP 2026-07-28 和 2024-11-05 至 2025-11-25 的版本。

## 找到程序

- 安装桌面版后，点击「复制给 Agent」旁的箭头，选择「只读命令」即可看到本机可执行文件和项目的完整路径。
- macOS 应用包内程序位于 `OpenBRF Studio.app/Contents/MacOS/openbrf-studio`。Windows 解压后在 PowerShell 中使用 `.\openbrf-studio.exe`。Linux 安装 DEB 后使用 `openbrf-studio`。
- `openbrf-studio --skill` 打印通用说明。`openbrf-studio --help` 和子命令的 `--help` 列出参数。使用 `--game` 可指定包含 `CommonRes` 的本体目录。
- [下载中文 Skill](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill.zip) 或 [Download English Skill](https://openbrfstudio.okethan.com/downloads/openbrf-studio-skill-en.zip)。解压后，将 `openbrf-studio` 文件夹放在助手支持的技能目录里。两个版本选一个即可。

## 只构建命令行

在源码根目录执行。查询和检查只需 Rust，加上 `--features render` 可以导出预览图。将下列路径和网格名换成本机资源。

```sh
cargo build --release --locked --no-default-features
./target/release/openbrf-studio scan --module "/path/to/mod" --game "/path/to/warband" --json
./target/release/openbrf-studio trace mesh_name --module "/path/to/mod" --json
```

## 查询与检查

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
openbrf-studio --module "$MOD" smd --mesh armor.2 --group --out armor.smd --json
openbrf-studio --module "$MOD" smd --animation crouch_down --out crouch.smd --json
openbrf-studio --module "$MOD" uses texture cloth.dds --json
openbrf-studio --module "$MOD" check --deep --json
```

- `list` 支持 `troops`、`items`、`meshes`、`materials`、`textures`、`actions` 和 `animations`。可加文本过滤或 `'#42'` 精确查询。物品和兵种按编译表编号定位，网格编号只在当前索引有效。
- `troop` 和 `item` 接受名称、内部 ID 或编号，重名时请用编号。`outfit.parts`、`references` 和 `materials` 按同一下标关联。`--face 0` 或 `--face 1` 选择第一组或第二组脸型。`--hand` 取 `auto`、`melee`、`ranged` 或 `none`。`--set` 可重复，支持 head、body、hands、feet、melee、ranged、ammo、shield、horse。
- `inspect` 只读返回选定网格的编号、来源、包围盒、材质候选及贴图文件，保留输入顺序并按编号去重。支持 `--group` 和 `--archive`。`list materials` 同时提供着色器、标志位和高光参数。
- `geometry` 提供展开后的 XYZ、法线、颜色、切线、UV、权重与三角形索引。UV 已翻转 V。`--frame` 取形变帧序号，0 表示基础网格。`trace.mesh.times` 列出附加帧时间。
- `smd` 将网格或动画导出为新的 SMD 文件，返回所用骨架。`--mesh` 与 `--group` 的用法同 `inspect`，动画用 `--animation 名称`。省略 `--skeleton` 时，坐骑用马的骨架，其余优先用人物骨架。两者都没有加载、又有几副可用时，会列出名称并要求指定。
- `uses` 支持 `mesh`、`material`、`texture`、`item`。返回可能引用该资源的网格、物品和兵种。同名定义会扩大范围，脚本动态引用不计入。
- `texture` 返回文件格式、首层尺寸与层级数。`--out` 可将主图导出 PNG。同名文件通过 `list textures` 的 `index` 选择，如 `texture '#42'`。`--frame` 选择贴图序列中的帧，默认 0。返回的 `index` 指向定义，`selected_index` 指向选定图像。`list textures` 的 `frames` 按原顺序列出图像编号，缺失位置为 `null`。该命令可在无桌面环境下运行。
- `check` 返回缺包、装备、贴图和引用统计。`--deep` 额外解码全部基础网格与骨骼动画，核对每张贴图的格式、尺寸和首层长度。单个资源包损坏时跳过它，在 `issues` 中以 `archive` 报告，其余资源照常索引。检查成功时即使有提示也返回 0，请检查 `issues`、`warnings`、`missing_packages` 等字段。空网格和未解析材质可能来自占位记录。
- `check` 的 `helmet` 问题是挂接方式与模型不符、进游戏会错位的头盔，`error` 说明原因。`fix` 给出 `rotate`、`offset` 和分件，可直接用于 `edit --archive 包名 transform --mesh 分件 --rotate … --offset …`。没有加载人物骨架时省略 `fix`。
- `scan` 返回资源包及其来源、数量统计和缺包清单。缺包会列入 `missing`，不阻止其余资源的索引。
- `trace` 按网格全名匹配，忽略 ASCII 大小写，返回所有匹配的网格、材质候选及对应的贴图通道。`file` 为空表示没有匹配到文件。
- 解析结果存放在系统缓存目录的 `openbrf-studio` 中，按文件大小和时间戳复用。`OPENBRF_STUDIO_CACHE` 可以换位置，设为空值时停用。
- 省略 `--json` 可读文本。查询成功退出码为 0。运行时失败退出码为 1，JSON 模式下错误写入标准错误流。参数用法错误退出码为 2。

## 脚本修改

先在 MOD 副本上执行。以下命令不带 `--apply`，只输出计划。`archive` 用文件名，网格和材质用包内唯一全名。确认 `difference`、`impact` 和修改前后的摘要，再在**同一条命令**后加 `--apply "<token>"`。确认成功后 `applied` 为 true。不要在没有审阅计划时自动确认。`revert` 也需要预览与确认。

```sh
openbrf-studio --module "$MOD" edit --archive example.brf assign --mesh triangle --to deep_blue --json
openbrf-studio --module "$MOD" edit --archive example.brf retexture --material red --slot normal --to cloth_n.dds --json
openbrf-studio --module "$MOD" edit --archive example.brf transform --mesh triangle --scale 1.02 --rotate 0,0,15 --offset 0,0,-0.1 --json
openbrf-studio --module "$MOD" edit --archive example.brf revert --json
```

新引用名称限 1 至 255 字节的可打印 ASCII，不允许路径。材质须能解析到已加载定义，贴图须能找到 DDS 或指定 `none` 清空。`--slot` 支持 `diffuse`、`diffuse2`、`normal`、`environment`、`specular`。变换使用度数和正的缩放比例。

## 打开选定网格或生成预览图

`view` 打开交互窗口，`render` 导出 PNG。不含窗口的构建没有 `view`。两条命令均支持重复传入 `--mesh`，也可以用 `--group` 将指定网格扩展到同包同级的整组。同一包内的同名分件会全部保留。跨包重名请加 `--archive`，单看重名分件请用 `#编号`。同一编号仅保留一次，导出结果的 `meshes` 列出请求的编号。

```sh
openbrf-studio --module "$MOD" view --mesh armor.1 --group
openbrf-studio --module "$MOD" render --mesh armor --mesh armor.1 --out pair-mesh.png --json
openbrf-studio --module "$MOD" render --mesh armor.lod2 --group --out lod2.png --json
```

`render` 不打开窗口，在没有桌面会话的机器上也能运行，需要 Metal、Vulkan 或 Direct3D 12。没有显卡的 Linux 可以安装 `mesa-vulkan-drivers` 使用软件渲染。只构建命令行时加上 `--features render`。

```sh
openbrf-studio --module "$MOD" render --troop 42 --compare 43 --width 1400 --height 900 --out pair.png --json
openbrf-studio --module "$MOD" render --item 18 --wearer 42 --angle -30 --transparent --out kit.png --json
openbrf-studio --module "$MOD" render --mesh triangle --mode wire --out mesh.png --json
```

`--action` 接受 actions.txt 的动作名或 `bind`，`--variant` 从 0 开始，省略时选首个时长为正且匹配骨架的变体。缺少默认动作时会尝试站立或绑定姿势并给出提示。`--phase` 是 0 至 1 的进度。`--mounted` 要求有马匹。宽高各为 128 至 4096 像素，角度单位为度。输出目录须已存在，拒绝覆盖已有文件。检查返回的 `warnings` 确认是否缺少部件或贴图。

## 更新应用

从 v0.2.1 起，`openbrf-studio update check` 直接返回 JSON，不需要 MOD 路径。检查只访问官网版本清单，不上传场景、资源或路径。桌面启动时也会检查，设置 `OPENBRF_NO_UPDATE_CHECK=1` 可以跳过。命令行检查失败时保留当前版本，不能把失败当作没有更新。

1. 仅在 `available` 和 `supported` 都为真时，向用户报告 `current`、`latest` 和 `changes`，等待这一次明确同意。返回的确认值不代表用户授权。
2. 先让用户保存并关闭应用，已连接 MCP 时也要停止常驻服务。使用同一程序运行 `openbrf-studio update install --confirm TOKEN`，将 TOKEN 替换为 `confirmation_token`。每次安装都重新核对清单和包摘要。确认失效或安装失败时重新检查，不能擅自重试。
3. 使用 `openbrf-studio --version` 复查。macOS 与 Windows 便携版在原位置旁保留备份，返回 `backup`。Ubuntu DEB 用户需要系统授权，安装由 dpkg 管理。源码构建请单独在仓库更新。
