# 预览约定

[OpenBRF Studio](../README.md) · [桌面指南](desktop.md) · [Agent 与 CLI](cli.md) · **预览约定**

## 坐标、相机和显示

- 首帧中全部位置点参与包围盒计算，包括无三角面引用的位置。展开「空间范围」查看磁盘 XYZ 的尺寸、中心和上下界。点击「原点」显示真实偏移，坐标轴长 0.5。
- 普通视图把文件坐标变为 `(-X,Z,Y)`，头盔视图保留 `(X,Y,Z)`。默认视野角 60°，单件相机距离为包围盒对角线的 0.78 倍。多件按整组顶点与视口比例统一取景。武器侧视是额外的便捷取景。切换视图不修改网格。
- 位置和法线按原索引展开。纹理纵坐标翻转一次。使用顶点色、首张底色、法线、高光和常见的透明度标志。第二底色和环境贴图可单独检查。光照和特殊着色器仍为近似。

## 资源查找顺序

- 核心包依次查找 MOD 的 Data、Resource 和本体的 CommonRes，再按 module.ini 声明加载资源。材质在当前 BRF 内取首个不区分大小写的同名定义，跨包取最后一个精确匹配。额外的同名候选可手动选择。
- DDS 依次查找 MOD 的 Textures、本体的 Textures、当前 BRF 所在目录。额外支持本体 TexturesHD 兜底。预览不依赖游戏的 scan_module_textures 开关。

## LOD 与纹理

- [OpenBRF Redux 的 Compute LODs](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/main_ImpExp.cpp#L36-L117) 从原模分别减面。[默认选项](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/askLodOptionsDialog.cpp#L45-L56) 勾选四级，保留面数目标依次为 50%、25%、12.5%、6.25%。Studio 读取并切换已有层级，暂未实现生成低模。
- 按 [OpenBRF 的 brfTexture.cpp](https://github.com/Swyter/openbrf-redux/blob/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03/brfTexture.cpp#L37-L49) 解读序列标志。帧数为 `((flags >> 24) & 15) * 4`，依次匹配 `名称_0.dds`、`名称_1.dds` 等。只有全部帧都能定位的序列才可用作新的材质引用。
- 支持 DXT1、DXT3、DXT5、常见未压缩 RGB、灰度 DDS 和 G16R16F，兼容扩展名为 DDS 的 JPEG。DDS 首层边长上限 8192。`render` 把 DXT 贴图连同自带的 mip 原样交给 GPU，没有 mip 时逐级取平均。桌面窗口逐块解码，视口上限 4096，人物或超过 32 件的组合上限 512，优先选用已有 mip 层。浮点数据按 0 至 1 显示，PNG 为每通道 8 位，立方体贴图仅读首面。项目不含游戏资源。
- 文件格式参考微软的 [DDS 像素格式](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-pixelformat)、[行宽与压缩块](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dx-graphics-dds-pguide)和 [Direct3D 9 格式枚举](https://learn.microsoft.com/en-us/windows/win32/direct3d9/d3dformat)。

## 参考实现

格式参考 [BRF 文件资料](https://github.com/Swyter/mab-tools/blob/master/mab_brf_file.bt)。对照 [OpenBRF Redux](https://github.com/Swyter/openbrf-redux/tree/c7596ba57a9f9d7f0f5b5c0ded12451ab7011a03) 的 saveLoad.cpp、brfMesh.cpp、glwidgets.cpp、iniData.cpp 和 brfMaterial.cpp 实现静态预览。骨骼和携带位置参考同一版本的 brfSkeleton.cpp、brfAnimation.cpp 和 carry_positions.txt，面部编码参考 [Swyter 的格式研究](https://gist.github.com/Swyter/0b03cdae54886afc5ff2e51f3d8f1223) 和 [Facegen 参数说明](https://commando.com.ua/mb/minimods/2969-facegen.html)。尚未做 Windows 原程序逐像素比对。
