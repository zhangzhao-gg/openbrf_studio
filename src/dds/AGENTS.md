# src/dds/
> L2 | 父级 [内核地图](../AGENTS.md)

- `surface.rs` 提取像素格式、选择缩略层并逐块解码或无缩放地流式导出 PNG。
- `raw.rs` 根据 DDS 通道掩码和行宽读取未压缩及双通道半精度像素。
- `encode.rs` 把外来模型的 PNG、JPEG、WebP 图片或单一颜色编码成带完整 mip 的 DXT 贴图。
- `jpeg.rs` 按文件签名识别 JPEG，限制解码尺寸后转为 RGBA。

[PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
