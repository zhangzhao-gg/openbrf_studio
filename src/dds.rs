/*
 * [INPUT]: DDS 文件与 texpresso
 * [OUTPUT]: 带宽高的 RGBA8 像素
 * [POS]: 资源库的纹理解码层
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 人物预览可选小尺寸 mip。IPC 头部为小端宽、高，后接 RGBA8。
use anyhow::{Result, bail, ensure};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};
use texpresso::Format;

pub fn rgba(path: &Path, preview: bool) -> Result<Vec<u8>> {
    let mut f = File::open(path)?;
    let mut h = [0; 128];
    f.read_exact(&mut h)?;
    ensure!(
        &h[..4] == b"DDS " && h[4..8] == 124u32.to_le_bytes(),
        "文件头不是 DDS"
    );
    let mut w = u32::from_le_bytes(h[16..20].try_into()?);
    let mut y = u32::from_le_bytes(h[12..16].try_into()?);
    ensure!(
        (1..=8192).contains(&w) && (1..=8192).contains(&y) && w * y <= 16_777_216,
        "贴图尺寸超限"
    );
    let format = match &h[84..88] {
        b"DXT1" => Format::Bc1,
        b"DXT3" => Format::Bc2,
        b"DXT5" => Format::Bc3,
        _ => bail!("仅支持 DXT1 / DXT3 / DXT5"),
    };
    let levels = u32::from_le_bytes(h[28..32].try_into()?);
    let limit = if preview { 512 } else { 8192 };
    let file_size = f.metadata()?.len();
    for _ in 1..levels.min(15) {
        if w.max(y) <= limit {
            break;
        }
        let next = f.stream_position()? + format.compressed_size(w as usize, y as usize) as u64;
        let (nw, ny) = ((w / 2).max(1), (y / 2).max(1));
        if next + format.compressed_size(nw as usize, ny as usize) as u64 > file_size {
            break;
        }
        f.seek(SeekFrom::Start(next))?;
        (w, y) = (nw, ny);
    }
    let mut block = vec![0; format.compressed_size(w as usize, y as usize)];
    f.read_exact(&mut block)?;
    let mut buf = vec![0; 8 + (w * y * 4) as usize];
    buf[..4].copy_from_slice(&w.to_le_bytes());
    buf[4..8].copy_from_slice(&y.to_le_bytes());
    format.decompress(&block, w as usize, y as usize, &mut buf[8..]);
    Ok(buf)
}
