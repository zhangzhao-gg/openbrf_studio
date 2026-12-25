/*
 * [INPUT]: 兵种面部编码、skins.txt 的范围及头部网格时间
 * [OUTPUT]: 发型、胡须、脸部材质选择与基础形变帧权重
 * [POS]: 角色预览的面部参数解析
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::Skin;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Shape {
    pub name: String,
    pub time: i32,
    pub min: f32,
    pub max: f32,
}

#[derive(Default, Clone, Copy)]
pub(super) struct FaceCode([u64; 4]);

impl FaceCode {
    pub fn parse(value: &str) -> Option<Self> {
        if value.len() != 64 || !value.is_ascii() {
            return None;
        }
        let mut words = [0; 4];
        for (word, raw) in words.iter_mut().zip(value.as_bytes().as_chunks::<16>().0) {
            *word = u64::from_str_radix(std::str::from_utf8(raw).ok()?, 16).ok()?;
        }
        Some(Self(words))
    }
    fn field(&self, offset: u8) -> usize {
        ((self.0[0] >> offset) & 63) as usize
    }
    pub fn face(&self) -> usize {
        self.field(12)
    }
    pub fn hair<'a>(&self, skin: &'a Skin) -> Option<&'a String> {
        component(&skin.hair, self.field(0))
    }
    pub fn beard<'a>(&self, skin: &'a Skin) -> Option<&'a String> {
        component(&skin.beard, self.field(6))
    }

    pub fn blend(&self, skin: &Skin, times: &[i32]) -> Vec<(u32, f32)> {
        skin.shapes
            .iter()
            .take(63)
            .enumerate()
            .filter_map(|(i, shape)| {
                let frame = times.iter().position(|&time| time == shape.time)? as u32 + 1;
                let weight = self.amount(i, shape);
                (weight != 0.).then_some((frame, weight))
            })
            .collect()
    }

    fn amount(&self, i: usize, shape: &Shape) -> f32 {
        // 每个 64 位字使用低 63 位，容纳 21 个三位滑块。
        let key = self.0[1 + i / 21] >> (3 * (i % 21)) & 7;
        shape.min + (shape.max - shape.min) * key as f32 / 7.
    }

    pub fn hair_tint(&self, colors: &[u32]) -> Option<u32> {
        let last = colors.len().checked_sub(1)?;
        let n = self.field(24) * last;
        let (i, r) = (n / 63, (n % 63) as u32);
        let (a, b) = (colors[i], colors[(i + 1).min(last)]);
        let mut result = 0;
        for shift in [0, 8, 16] {
            let (x, y) = ((a >> shift) & 255, (b >> shift) & 255);
            result |= ((x * (63 - r) + y * r + 31) / 63) << shift;
        }
        Some(result)
    }
}

// 0 表示光头或无须。肤色索引仍然从 0 开始。
fn component(values: &[String], code: usize) -> Option<&String> {
    code.checked_sub(1).and_then(|i| values.get(i))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zero_omits_hair_and_beard() {
        let ids = vec!["one".to_owned(), "two".to_owned()];
        assert!(component(&ids, 0).is_none());
        assert_eq!(component(&ids, 1), Some(&ids[0]));
        assert_eq!(component(&ids, 2), Some(&ids[1]));
        assert!(component(&ids, 3).is_none());
    }
    #[test]
    fn separate_blocks_and_reversed_slider() {
        let code = FaceCode([63 << 24, 7 << 60, 2, 0]);
        let slider = Shape {
            name: String::new(),
            time: 10,
            min: 1.,
            max: -6.,
        };
        assert_eq!(code.amount(20, &slider), -6.);
        assert_eq!(code.amount(21, &slider), -1.);
        assert_eq!(code.hair_tint(&[0xffffff, 0x101010]), Some(0x101010));
    }
}
