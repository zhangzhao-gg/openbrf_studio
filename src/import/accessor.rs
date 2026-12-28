/*
 * [INPUT]: glTF 的访问器和已经载入的数据块
 * [OUTPUT]: 每个元素 N 个小数，用整数保存的按规范换算
 * [POS]: glTF 数值的读取处，数据越界或分量数不符时报错
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};
use gltf::{
    Accessor,
    accessor::{DataType, sparse::IndexType},
    buffer::View,
};

pub(super) struct Data {
    pub buffers: Vec<Vec<u8>>,
}

impl Data {
    pub fn view(&self, view: &View<'_>) -> Result<&[u8]> {
        let bytes = self.buffers.get(view.buffer().index());
        let end = view.offset().checked_add(view.length());
        bytes
            .zip(end)
            .and_then(|(bytes, end)| bytes.get(view.offset()..end))
            .context("glTF 数据越界")
    }

    /// 从 `offset` 起的 `count` 个元素，每个 `size` 字节。
    fn rows<'a>(
        &'a self,
        view: &View<'_>,
        offset: usize,
        size: usize,
        count: usize,
    ) -> Result<impl Iterator<Item = &'a [u8]> + use<'a>> {
        let bytes = self.view(view)?;
        let step = view.stride().unwrap_or(size);
        let end = |last: usize| {
            let start = last.checked_mul(step)?.checked_add(offset)?;
            start.checked_add(size)
        };
        let last = count.checked_sub(1);
        ensure!(
            last.is_none_or(|last| end(last).is_some_and(|end| end <= bytes.len())),
            "glTF 数据越界"
        );
        Ok((0..count).map(move |i| &bytes[offset + i * step..][..size]))
    }
}

fn number(bytes: &[u8], kind: DataType) -> f64 {
    match kind {
        DataType::I8 => f64::from(bytes[0].cast_signed()),
        DataType::U8 => f64::from(bytes[0]),
        DataType::I16 => f64::from(i16::from_le_bytes([bytes[0], bytes[1]])),
        DataType::U16 => f64::from(u16::from_le_bytes([bytes[0], bytes[1]])),
        DataType::U32 => f64::from(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
        DataType::F32 => f64::from(f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])),
    }
}

/// 访问器的全部元素。标明 normalized 的整数换算到 0 到 1 或 -1 到 1，没有标明的保持原值。
pub(super) fn read<const N: usize>(accessor: &Accessor<'_>, data: &Data) -> Result<Vec<[f64; N]>> {
    ensure!(
        accessor.dimensions().multiplicity() == N,
        "glTF 数据的分量数不对"
    );
    let kind = accessor.data_type();
    let most = match kind {
        DataType::I8 if accessor.normalized() => 127.,
        DataType::U8 if accessor.normalized() => 255.,
        DataType::I16 if accessor.normalized() => 32767.,
        DataType::U16 if accessor.normalized() => 65535.,
        _ => 1.,
    };
    let element = |bytes: &[u8]| {
        std::array::from_fn(|i| {
            let value = number(&bytes[i * kind.size()..], kind);
            // 有符号整数的负数一侧多一个值，也算作 -1
            if most == 1. {
                value
            } else {
                (value / most).max(-1.)
            }
        })
    };
    let (size, count) = (kind.size() * N, accessor.count());
    let mut out: Vec<[f64; N]> = match accessor.view() {
        Some(view) => {
            let rows = data.rows(&view, accessor.offset(), size, count)?;
            rows.map(element).collect()
        }
        // 只写了改动的稀疏数据，其余元素是 0
        None => vec![[0.; N]; count],
    };
    if let Some(sparse) = accessor.sparse() {
        let (indices, values) = (sparse.indices(), sparse.values());
        let index = match indices.index_type() {
            IndexType::U8 => DataType::U8,
            IndexType::U16 => DataType::U16,
            IndexType::U32 => DataType::U32,
        };
        let count = sparse.count();
        let places = data.rows(&indices.view(), indices.offset(), index.size(), count)?;
        let values = data.rows(&values.view(), values.offset(), size, count)?;
        for (place, value) in places.zip(values) {
            let slot = out.get_mut(number(place, index) as usize);
            *slot.context("glTF 数据越界")? = element(value);
        }
    }
    Ok(out)
}
