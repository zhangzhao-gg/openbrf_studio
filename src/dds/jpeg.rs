/*
 * [INPUT]: JPEG 文件签名与已打开的纹理文件
 * [OUTPUT]: 和 DDS 相同的宽高与 RGBA8 像素
 * [POS]: 兼容扩展名为 DDS 的 JPEG 资源
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use std::io::{Read, Seek};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

pub(super) fn read(mut file: std::fs::File) -> Result<Vec<u8>> {
    ensure!(file.metadata()?.len() <= 64 * 1024 * 1024, "JPEG 文件过大");
    file.rewind()?;
    let mut data = vec![];
    file.read_to_end(&mut data)?;
    decode(&data)
}

pub(super) fn decode(data: &[u8]) -> Result<Vec<u8>> {
    let options = DecoderOptions::default()
        .set_max_width(8192)
        .set_max_height(8192)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut jpeg = JpegDecoder::new_with_options(ZCursor::new(data), options);
    jpeg.decode_headers()?;
    let (w, h) = jpeg.dimensions().context("JPEG 缺少尺寸")?;
    let mut rgba = super::buffer(w as u32, h as u32)?;
    ensure!(
        jpeg.output_buffer_size() == Some(rgba.len() - 8),
        "JPEG 输出格式不匹配"
    );
    jpeg.decode_into(&mut rgba[8..])?;
    Ok(rgba)
}
