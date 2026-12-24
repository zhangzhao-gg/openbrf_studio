/*
 * [INPUT]: DDS 像素格式、行宽与原始数据
 * [OUTPUT]: 规范化的 RGB、灰度和半精度 RG 通道
 * [POS]: 非块压缩 DDS 的解码与尺寸计算
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::word;
use anyhow::{Result, ensure};

#[derive(Clone, Copy)]
pub(super) struct Raw {
    stride: usize,
    masks: Option<[u32; 4]>,
    pitch: usize,
}

impl Raw {
    pub fn parse(header: &[u8]) -> Result<Self> {
        let flags = word(header, 80);
        let pitch = if word(header, 8) & 8 != 0 {
            word(header, 20) as usize
        } else {
            0
        };
        // 旧 Direct3D 编号 112 对应红、绿各 16 位浮点。
        if word(header, 84) == 112 {
            return Ok(Self {
                stride: 4,
                masks: None,
                pitch,
            });
        }
        ensure!(
            flags & 4 == 0 && flags & (0x40 | 0x20000) != 0,
            "未支持的 DDS 像素格式"
        );
        let bits = word(header, 88);
        ensure!(matches!(bits, 8 | 16 | 24 | 32), "未支持的 DDS 位深");
        let mut masks = std::array::from_fn(|i| word(header, 92 + i * 4));
        if flags & 1 == 0 {
            masks[3] = 0;
        }
        if flags & 0x20000 != 0 {
            masks[1] = masks[0];
            masks[2] = masks[0];
        }
        ensure!(masks[..3].iter().all(|m| *m != 0), "缺少 DDS 颜色掩码");
        for &mask in masks.iter().filter(|&&n| n != 0) {
            let n = mask >> mask.trailing_zeros();
            ensure!(
                u64::from(mask) < 1u64 << bits && n & (n.wrapping_add(1)) == 0,
                "无效 DDS 通道掩码"
            );
        }
        Ok(Self {
            stride: bits as usize / 8,
            masks: Some(masks),
            pitch,
        })
    }

    pub fn row(self, w: usize, level: u32) -> usize {
        let packed = w * self.stride;
        if level == 0 && (packed..=packed + 16).contains(&self.pitch) {
            self.pitch
        } else {
            packed
        }
    }

    pub fn decode(self, src: &[u8], w: usize, level: u32, dst: &mut [u8]) {
        for (line, out) in src
            .chunks_exact(self.row(w, level))
            .zip(dst.chunks_exact_mut(w * 4))
        {
            for (raw, pixel) in line
                .chunks_exact(self.stride)
                .zip(out.as_chunks_mut::<4>().0)
            {
                let color = match self.masks {
                    Some(masks) => {
                        let mut b = [0; 4];
                        b[..self.stride].copy_from_slice(raw);
                        masks.map(|mask| channel(u32::from_le_bytes(b), mask))
                    }
                    None => [half(raw[0], raw[1]), half(raw[2], raw[3]), 0, 255],
                };
                pixel.copy_from_slice(&color)
            }
        }
    }
}

fn channel(word: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 255;
    }
    let shift = mask.trailing_zeros();
    let max = (mask >> shift) as u64;
    let value = ((word & mask) >> shift) as u64;
    ((255 * value + max / 2) / max) as u8
}

// 预览限定在 0 到 1。负数、非数值和不足一个灰度级的非正规数归零。
fn half(lo: u8, hi: u8) -> u8 {
    let bits = u16::from_le_bytes([lo, hi]);
    let exp = (bits >> 10) & 31;
    let fraction = bits & 1023;
    if bits & 0x8000 != 0 || exp == 0 || (exp == 31 && fraction != 0) {
        return 0;
    }
    if exp >= 15 {
        return 255;
    }
    ((1024 + fraction) as f32 * 2f32.powi(exp as i32 - 25) * 255.).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scales_5551_and_half_pair() {
        assert_eq!(channel(0x7c00, 0x7c00), 255);
        assert_eq!(channel(0x8000, 0x8000), 255);
        assert_eq!(channel(0x0010, 0x001f), 132);
        assert_eq!(half(0, 0x38), 128);
        assert_eq!(half(0, 0x3c), 255);
        assert_eq!(half(0, 0xbc), 0);
    }
}
