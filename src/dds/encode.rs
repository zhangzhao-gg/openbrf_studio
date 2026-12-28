/*
 * [INPUT]: PNG、JPEG、WebP、DDS 字节或单一颜色
 * [OUTPUT]: 带完整 mip 的 DXT1 或 DXT5 贴图
 * [POS]: 外来模型的贴图转换
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, bail, ensure};
use texpresso::{Format, Params};

struct Picture {
    width: usize,
    height: usize,
    /// 线性排列的 RGBA8。
    pixels: Vec<[u8; 4]>,
}

fn png(bytes: &[u8]) -> Result<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let (width, height) = reader.info().size();
    super::size(width, height)?;
    let size = reader.output_buffer_size().context("PNG 过大")?;
    let mut data = vec![0; size];
    let frame = reader.next_frame(&mut data)?;
    let data = &data[..frame.buffer_size()];
    let pixels: Vec<[u8; 4]> = match frame.color_type {
        png::ColorType::Rgba => data.as_chunks::<4>().0.to_vec(),
        png::ColorType::Rgb => {
            let rgb = data.as_chunks::<3>().0.iter();
            rgb.map(|&[r, g, b]| [r, g, b, 255]).collect()
        }
        png::ColorType::Grayscale => data.iter().map(|&v| [v, v, v, 255]).collect(),
        png::ColorType::GrayscaleAlpha => {
            let pairs = data.as_chunks::<2>().0.iter();
            pairs.map(|&[v, a]| [v, v, v, a]).collect()
        }
        png::ColorType::Indexed => bail!("PNG 调色板没有展开"),
    };
    Ok(Picture {
        width: width as usize,
        height: height as usize,
        pixels,
    })
}

fn webp(bytes: &[u8]) -> Result<Picture> {
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes))?;
    let (width, height) = decoder.dimensions();
    super::size(width, height)?;
    let mut data = vec![0; decoder.output_buffer_size().context("WebP 过大")?];
    decoder.set_memory_limit(data.len().saturating_mul(4));
    decoder.read_image(&mut data)?;
    let pixels = if decoder.has_alpha() {
        data.as_chunks::<4>().0.to_vec()
    } else {
        let rgb = data.as_chunks::<3>().0.iter();
        rgb.map(|&[r, g, b]| [r, g, b, 255]).collect()
    };
    Ok(Picture {
        width: width as usize,
        height: height as usize,
        pixels,
    })
}

impl Picture {
    fn jpeg(bytes: &[u8]) -> Result<Self> {
        let data = super::jpeg::decode(bytes)?;
        Ok(Self {
            width: super::word(&data, 0) as usize,
            height: super::word(&data, 4) as usize,
            pixels: data[8..].as_chunks::<4>().0.to_vec(),
        })
    }

    /// 取面积平均缩到指定尺寸，放大时取最近的像素。
    fn resized(&self, width: usize, height: usize) -> Self {
        let span = |i: usize, from: usize, to: usize| {
            let start = i * from / to;
            start..((i + 1) * from).div_ceil(to).max(start + 1).min(from)
        };
        let mut pixels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let mut sum = [0u32; 4];
                let mut count = 0;
                for sy in span(y, self.height, height) {
                    for sx in span(x, self.width, width) {
                        let p = self.pixels[sy * self.width + sx];
                        for (total, v) in sum.iter_mut().zip(p) {
                            *total += u32::from(v);
                        }
                        count += 1;
                    }
                }
                pixels.push(sum.map(|v| ((v + count / 2) / count) as u8));
            }
        }
        Self {
            width,
            height,
            pixels,
        }
    }

    fn blocks(&self, format: Format, out: &mut Vec<u8>) {
        let start = out.len();
        out.resize(start + format.compressed_size(self.width, self.height), 0);
        let params = Params {
            algorithm: texpresso::Algorithm::RangeFit,
            ..Params::default()
        };
        format.compress(
            self.pixels.as_flattened(),
            self.width,
            self.height,
            params,
            &mut out[start..],
        );
    }

    fn dds(self) -> Vec<u8> {
        // 引擎的 mip 和压缩块都要求边长是 2 的幂
        let side = |v: usize| {
            let up = v.next_power_of_two();
            (if up - v > v - up / 2 { up / 2 } else { up }).clamp(4, 4096)
        };
        let (width, height) = (side(self.width), side(self.height));
        let mut picture = if (width, height) == (self.width, self.height) {
            self
        } else {
            self.resized(width, height)
        };
        let solid = picture.pixels.iter().all(|p| p[3] == 255);
        let (format, code) = if solid {
            (Format::Bc1, b"DXT1")
        } else {
            (Format::Bc3, b"DXT5")
        };
        let levels = width.max(height).ilog2() + 1;
        let mut out = vec![0; 128];
        out[..4].copy_from_slice(b"DDS ");
        out[84..88].copy_from_slice(code);
        for (at, value) in [
            (4, 124),
            // 尺寸、像素格式、mip 数和首层大小有效
            (8, 0x000a_1007),
            (12, height as u32),
            (16, width as u32),
            (20, format.compressed_size(width, height) as u32),
            (28, levels),
            (76, 32),
            (80, 4),
            (108, 0x0040_1008),
        ] {
            out[at..at + 4].copy_from_slice(&u32::to_le_bytes(value));
        }
        loop {
            picture.blocks(format, &mut out);
            if picture.width == 1 && picture.height == 1 {
                return out;
            }
            let (w, h) = (picture.width / 2, picture.height / 2);
            picture = picture.resized(w.max(1), h.max(1));
        }
    }
}

/// 把图片转成 DDS，颜色系数乘进像素。已是 DDS 且不需要染色时原样返回。
pub(crate) fn encode(image: Option<&[u8]>, color: [f32; 4], alpha: bool) -> Result<Vec<u8>> {
    let tint = color.map(|v| v.clamp(0., 1.));
    let mut picture = match image {
        Some(bytes) if bytes.starts_with(b"DDS ") => {
            ensure!(bytes.len() > 128, "DDS 不完整");
            return Ok(bytes.to_vec());
        }
        Some(bytes) if bytes.starts_with(&[0x89, b'P', b'N', b'G']) => png(bytes)?,
        Some(bytes) if bytes.starts_with(&[0xff, 0xd8, 0xff]) => Picture::jpeg(bytes)?,
        Some(bytes) if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => {
            webp(bytes)?
        }
        Some(_) => bail!("贴图需要是 PNG、JPEG、WebP 或 DDS"),
        None => Picture {
            width: 4,
            height: 4,
            pixels: vec![[255; 4]; 16],
        },
    };
    // glTF 和 FBX 的颜色系数是线性值，贴图按 sRGB 保存
    let gamma = |v: f32| {
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1. / 2.4) - 0.055
        }
    };
    let factor = [gamma(tint[0]), gamma(tint[1]), gamma(tint[2]), tint[3]];
    for pixel in &mut picture.pixels {
        for (v, k) in pixel.iter_mut().zip(factor) {
            *v = (f32::from(*v) * k).round() as u8;
        }
        if !alpha {
            pixel[3] = 255;
        }
    }
    Ok(picture.dds())
}

#[test]
fn keeps_colour_and_builds_every_mip() {
    let dds = encode(None, [1., 0., 0., 1.], false).unwrap();
    // 4×4、2×2、1×1 各占一个 8 字节的块
    assert_eq!(dds.len(), 128 + 24);
    let mut out = [0; 64];
    Format::Bc1.decompress(&dds[128..], 4, 4, &mut out);
    assert!(
        out.as_chunks::<4>()
            .0
            .iter()
            .all(|p| *p == [255, 0, 0, 255])
    );
}
