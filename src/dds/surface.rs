/*
 * [INPUT]: 已校验格式、纹理文件与输出尺寸
 * [OUTPUT]: 首层元数据、逐行解码、限尺寸预览与原尺寸 PNG
 * [POS]: 大纹理的有界读取与导出
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Codec, buffer, jpeg, word};
#[cfg(feature = "render")]
use super::{Texels, Texture};
use anyhow::{Result, ensure};
use std::{
    fs::File,
    io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write},
    path::Path,
};

#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub levels: u32,
    pub format: String,
}

enum Content {
    Dds(File, Codec),
    Jpeg(Vec<u8>),
}

pub(crate) struct Surface {
    pub info: Info,
    content: Content,
    level: u32,
}

impl Surface {
    pub fn open(path: &Path) -> Result<Self> {
        let mut file = File::open(path)?;
        let mut h = [0; 128];
        file.read_exact(&mut h)?;
        if h.starts_with(&[255, 216, 255]) {
            let bytes = jpeg::read(file)?;
            let info = Info {
                width: word(&bytes, 0),
                height: word(&bytes, 4),
                levels: 1,
                format: "JPEG".into(),
            };
            return Ok(Self {
                info,
                content: Content::Jpeg(bytes),
                level: 0,
            });
        }
        ensure!(
            &h[..4] == b"DDS " && word(&h, 4) == 124 && word(&h, 76) == 32,
            "无效 DDS 文件头"
        );
        let (width, height) = (word(&h, 16), word(&h, 12));
        ensure!(
            (1..=8192).contains(&width) && (1..=8192).contains(&height),
            "贴图边长超过 8192 或为空"
        );
        let codec = Codec::parse(&h)?;
        ensure!(
            128 + codec.bytes(width, height, 0) as u64 <= file.metadata()?.len(),
            "DDS 像素数据截断"
        );
        let format = match word(&h, 84) {
            112 => "G16R16F".into(),
            0 => format!("{} 位未压缩", word(&h, 88)),
            _ => String::from_utf8_lossy(&h[84..88]).into_owned(),
        };
        let info = Info {
            width,
            height,
            format,
            levels: word(&h, 28).clamp(1, 14),
        };
        Ok(Self {
            info,
            content: Content::Dds(file, codec),
            level: 0,
        })
    }

    fn select_level(&mut self, limit: u32) -> Result<()> {
        let Content::Dds(file, codec) = &mut self.content else {
            return Ok(());
        };
        let (w, h) = (&mut self.info.width, &mut self.info.height);
        let mut pos = 128u64;
        let len = file.metadata()?.len();
        while (*w).max(*h) > limit && self.level + 1 < self.info.levels {
            let next = pos + codec.bytes(*w, *h, self.level) as u64;
            let (nw, nh) = ((*w / 2).max(1), (*h / 2).max(1));
            if next + codec.bytes(nw, nh, self.level + 1) as u64 > len {
                break;
            }
            (*w, *h, pos) = (nw, nh, next);
            self.level += 1;
        }
        file.seek(SeekFrom::Start(pos))?;
        Ok(())
    }

    pub fn rows(self, mut emit: impl FnMut(&[u8]) -> Result<()>) -> Result<()> {
        let (w, h) = (self.info.width, self.info.height);
        let stride = w as usize * 4;
        let (file, codec) = match self.content {
            Content::Dds(f, c) => (f, c),
            Content::Jpeg(rgba) => {
                for line in rgba[8..].chunks_exact(stride) {
                    emit(line)?;
                }
                return Ok(());
            }
        };
        let mut reader = BufReader::with_capacity(128 * 1024, file);
        let mut src = vec![0; codec.bytes(w, 4, self.level)];
        let mut dst = vec![0; stride * 4];
        // DXT 使用 4×4 块。末行可以不足四个像素高。
        for y in (0..h).step_by(4) {
            let rows = (h - y).min(4);
            let bytes = &mut src[..codec.bytes(w, rows, self.level)];
            reader.read_exact(bytes)?;
            let pixels = &mut dst[..stride * rows as usize];
            match codec {
                Codec::Block(f) => f.decompress(bytes, w as usize, rows as usize, pixels),
                Codec::Plain(f) => f.decode(bytes, w as usize, self.level, pixels),
            }
            for line in pixels.chunks_exact(stride) {
                emit(line)?;
            }
        }
        Ok(())
    }

    pub fn preview(mut self, small: bool) -> Result<Vec<u8>> {
        let limit = if small { 512 } else { 4096 };
        self.select_level(limit)?;
        let (w, h) = (self.info.width, self.info.height);
        let step = w.max(h).div_ceil(limit);
        let mut data = buffer(w.div_ceil(step), h.div_ceil(step))?;
        let mut out = &mut data[8..];
        let mut y = 0u32;
        self.rows(|row| {
            if y.is_multiple_of(step) {
                if step == 1 {
                    out.write_all(row)?;
                } else {
                    for pixel in row.as_chunks::<4>().0.iter().step_by(step as usize) {
                        out.write_all(pixel)?;
                    }
                }
            }
            y += 1;
            Ok(())
        })?;
        Ok(data)
    }

    /// 供 GPU 直接使用的像素。块压缩保持原样并带上文件自带的 mip，其余格式解码为 RGBA8。
    #[cfg(feature = "render")]
    pub fn texture(self) -> Result<Texture> {
        let (width, height) = (self.info.width, self.info.height);
        if let Content::Dds(file, Codec::Block(format)) = &self.content
            && width.is_multiple_of(4)
            && height.is_multiple_of(4)
            && self.info.levels > 1
        {
            let len = file.metadata()?.len() - 128;
            let (mut levels, mut used) = (0, 0);
            while levels < self.info.levels {
                let (w, h) = ((width >> levels).max(1), (height >> levels).max(1));
                let next = used + format.compressed_size(w as usize, h as usize) as u64;
                if next > len || (levels > 0 && (width >> levels) | (height >> levels) == 0) {
                    break;
                }
                used = next;
                levels += 1;
            }
            let mut bytes = vec![0; used as usize];
            let mut file = file;
            file.seek(SeekFrom::Start(128))?;
            file.read_exact(&mut bytes)?;
            return Ok(Texture {
                width,
                height,
                levels,
                texels: Texels::Block(*format),
                bytes,
            });
        }
        self.pixels()
    }

    /// 解码为 RGBA8，边长不超过 4096。
    #[cfg(feature = "render")]
    pub fn pixels(self) -> Result<Texture> {
        let mut bytes = self.preview(false)?;
        let (width, height) = (word(&bytes, 0), word(&bytes, 4));
        bytes.drain(..8);
        Ok(Texture {
            width,
            height,
            levels: 1,
            texels: Texels::Rgba,
            bytes,
        })
    }

    pub fn png(self, output: &mut File) -> Result<()> {
        let mut buf = BufWriter::new(output);
        let mut encoder = png::Encoder::new(&mut buf, self.info.width, self.info.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header()?;
        let mut stream = writer.stream_writer()?;
        self.rows(|line| Ok(stream.write_all(line)?))?;
        stream.finish()?;
        writer.finish()?;
        buf.flush()?;
        Ok(())
    }
}
