/*
 * [INPUT]: BRF 解析器和原始字节
 * [OUTPUT]: Archive、Record、encoded 与重组校验
 * [POS]: 保留所有未改记录，按磁盘版本写回
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */

use super::{Reader, parse, read_bank};
use anyhow::{Context, Result, ensure};

pub(crate) fn encoded(value: &str) -> Vec<u8> {
    let mut out = (value.len() as u32).to_le_bytes().to_vec();
    out.extend(value.as_bytes());
    out
}

#[derive(Default)]
pub(crate) struct Archive {
    pub warband: bool,
    pub(super) sections: Vec<(String, Vec<Record>)>,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Record {
    pub name: String,
    raw_name: Vec<u8>,
    pub data: Vec<u8>,
}
impl Record {
    pub fn new(name: &str, data: Vec<u8>) -> Self {
        Self {
            name: name.to_owned(),
            raw_name: encoded(name),
            data,
        }
    }
    pub fn rename(&mut self, name: &str) {
        if self.name != name {
            self.raw_name = encoded(name);
            self.name = name.to_owned()
        }
    }
    pub fn field(&self, index: usize) -> Result<String> {
        let mut r = Reader(&self.data);
        r.int()?;
        for _ in 0..index {
            r.text()?;
        }
        r.text()
    }
    pub fn set(&mut self, index: usize, value: &str) -> Result<()> {
        let mut r = Reader(&self.data);
        r.int()?;
        for _ in 0..index {
            r.text()?;
        }
        let start = self.data.len() - r.0.len();
        if r.text()? != value {
            let end = self.data.len() - r.0.len();
            self.data.splice(start..end, encoded(value));
        }
        Ok(())
    }
}
impl Archive {
    pub fn empty(warband: bool) -> Self {
        Self {
            warband,
            ..Self::default()
        }
    }
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut a = Self::default();
        read_bank(bytes, Some(&mut a))?;
        Ok(a)
    }
    pub(super) fn section(&mut self, kind: &str) {
        self.sections.push((kind.into(), vec![]))
    }
    pub(super) fn push(&mut self, name: String, label: &[u8], payload: &[u8]) {
        self.sections.last_mut().unwrap().1.push(Record {
            name,
            raw_name: label.to_vec(),
            data: payload.to_vec(),
        })
    }
    pub fn records(&self, kind: &str) -> impl Iterator<Item = &Record> {
        self.sections
            .iter()
            .filter(move |s| s.0 == kind)
            .flat_map(|s| &s.1)
    }
    pub fn records_mut(&mut self, kind: &str) -> impl Iterator<Item = &mut Record> {
        self.sections
            .iter_mut()
            .filter(move |s| s.0 == kind)
            .flat_map(|s| &mut s.1)
    }
    pub fn one(&self, kind: &str, name: &str) -> Result<&Record> {
        let mut hits = self
            .records(kind)
            .filter(|r| r.name.eq_ignore_ascii_case(name));
        let r = hits
            .next()
            .with_context(|| format!("找不到 {kind} {name}"))?;
        ensure!(hits.next().is_none(), "同包内 {kind} {name} 重名");
        Ok(r)
    }
    pub fn remove(&mut self, kind: &str, name: &str) -> Result<()> {
        self.one(kind, name)?;
        for (_, list) in self.sections.iter_mut().filter(|s| s.0 == kind) {
            list.retain(|r| !r.name.eq_ignore_ascii_case(name));
        }
        Ok(())
    }
    /// 去掉同名记录，没有时不报错。
    pub fn discard(&mut self, kind: &str, name: &str) {
        for (_, list) in self.sections.iter_mut().filter(|s| s.0 == kind) {
            list.retain(|r| !r.name.eq_ignore_ascii_case(name));
        }
    }
    pub fn insert(&mut self, kind: &str, r: Record) {
        if let Some(s) = self.sections.iter_mut().find(|s| s.0 == kind) {
            s.1.push(r);
            return;
        }
        let order = ["texture", "shader", "material", "mesh"];
        let rank = |k: &str| order.iter().position(|&v| v == k).unwrap_or(order.len());
        let index = self
            .sections
            .iter()
            .position(|s| rank(&s.0) > rank(kind))
            .unwrap_or(self.sections.len());
        self.sections.insert(index, (kind.into(), vec![r]));
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        let mut out = vec![];
        if self.warband {
            out.extend(encoded("rfver "));
            out.extend(1u32.to_le_bytes());
        }
        for (kind, list) in &self.sections {
            if list.is_empty() {
                continue;
            }
            out.extend(encoded(kind));
            out.extend(u32::try_from(list.len())?.to_le_bytes());
            for r in list {
                out.extend(&r.raw_name);
                out.extend(&r.data);
            }
        }
        out.extend(encoded("end"));
        parse(&out).context("输出 BRF 校验失败")?;
        Ok(out)
    }
}
