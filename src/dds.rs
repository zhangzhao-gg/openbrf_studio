/*
 * [INPUT]: DDS 文件、原始通道解码与 texpresso
 * [OUTPUT]: 像素格式、首层尺寸和带宽高的 RGBA8
 * [POS]: 资源库的纹理解码入口
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 小尺寸预览优先读 mip 层。IPC 头部为小端宽、高，后接 RGBA8。
mod encode;
mod jpeg;
mod raw;
mod surface;
use anyhow::{Result, ensure};
pub(crate) use encode::encode;
use std::path::Path;
pub use surface::Info;
pub(crate) use surface::Surface;
use texpresso::Format;

fn word(bytes: &[u8], start: usize) -> u32 {
    u32::from_le_bytes(bytes[start..start + 4].try_into().unwrap())
}

fn size(w: u32, h: u32) -> Result<()> {
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&h) && w * h <= 16_777_216,
        "贴图尺寸超限"
    );
    Ok(())
}

fn buffer(w: u32, h: u32) -> Result<Vec<u8>> {
    size(w, h)?;
    let mut buf = vec![0; 8 + (w * h * 4) as usize];
    buf[..4].copy_from_slice(&w.to_le_bytes());
    buf[4..8].copy_from_slice(&h.to_le_bytes());
    Ok(buf)
}

enum Codec {
    Block(Format),
    Plain(raw::Raw),
}
impl Codec {
    fn parse(h: &[u8]) -> Result<Self> {
        let f = match &h[84..88] {
            b"DXT1" => Format::Bc1,
            b"DXT3" => Format::Bc2,
            b"DXT5" => Format::Bc3,
            _ => return Ok(Self::Plain(raw::Raw::parse(h)?)),
        };
        Ok(Self::Block(f))
    }
    fn bytes(&self, w: u32, h: u32, level: u32) -> usize {
        match self {
            Self::Block(f) => f.compressed_size(w as usize, h as usize),
            Self::Plain(f) => f.row(w as usize, level) * h as usize,
        }
    }
}

/// 可直接上传到 GPU 的贴图，各级 mip 依次相接。
#[cfg(feature = "render")]
pub(crate) struct Texture {
    pub width: u32,
    pub height: u32,
    pub levels: u32,
    pub texels: Texels,
    pub bytes: Vec<u8>,
}

#[cfg(feature = "render")]
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Texels {
    Block(Format),
    Rgba,
}

pub fn rgba(path: &Path, preview: bool) -> Result<Vec<u8>> {
    Surface::open(path)?.preview(preview)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn respects_bgr_masks_row_padding_and_alpha() {
        let mut f = tempfile::NamedTempFile::new().unwrap();
        let mut h = [0u8; 128];
        h[0..4].copy_from_slice(b"DDS ");
        for (i, value) in [
            (4, 124u32),
            (8, 8),
            (12, 2),
            (16, 1),
            (20, 4),
            (76, 32),
            (80, 64),
            (88, 24),
            (92, 0xff0000),
            (96, 0xff00),
            (100, 0xff),
        ] {
            h[i..i + 4].copy_from_slice(&value.to_le_bytes());
        }
        f.write_all(&h).unwrap();
        f.write_all(&[10, 20, 30, 99, 40, 50, 60, 99]).unwrap();
        assert_eq!(
            &rgba(f.path(), false).unwrap()[8..],
            &[30, 20, 10, 255, 60, 50, 40, 255]
        );
        f.as_file().set_len(135).unwrap();
        assert!(rgba(f.path(), false).is_err());
    }
}
