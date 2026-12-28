/*
 * [INPUT]: skins.txt、item_kinds1.txt 等编译表的原文
 * [OUTPUT]: 按记录分开、只在末尾追加的表
 * [POS]: 编译后的脚本按顺序号引用记录，所以已有记录逐字节不动
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use anyhow::{Context, Result, ensure};

pub(crate) struct Rows {
    /// 总数之前的内容。
    head: String,
    /// 总数所在的整行，保留原来的空格。
    line: String,
    count: usize,
    /// 总数之后的全部内容，含换行。
    body: String,
    ending: &'static str,
}

impl Rows {
    /// `lines` 是总数前面有几行。
    pub fn parse(bytes: &[u8], lines: usize) -> Result<Self> {
        let text = std::str::from_utf8(bytes).context("编译表含有非 UTF-8 文字")?;
        let start: usize = text.split_inclusive('\n').take(lines).map(str::len).sum();
        let (line, _) = text[start..].split_once('\n').context("编译表不完整")?;
        let count = line.trim().parse().context("编译表缺少总数")?;
        Ok(Self {
            head: text[..start].to_owned(),
            line: line.trim_end_matches('\r').to_owned(),
            count,
            body: text[start + line.len() + 1..].to_owned(),
            ending: if text.contains("\r\n") { "\r\n" } else { "\n" },
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// 加在末尾，返回新记录的编号。
    pub fn push(&mut self, record: &str) -> usize {
        if !self.body.is_empty() && !self.body.ends_with('\n') {
            self.body.push_str(self.ending);
        }
        self.body.push_str(&record.replace('\n', self.ending));
        self.count += 1;
        self.count - 1
    }

    /// 一次加上几条记录。
    pub fn extend(&mut self, records: &str, count: usize) {
        self.push(records);
        self.count += count.saturating_sub(1);
    }

    /// 原位换掉一条记录，编号不变。`old` 必须是当初写入的原文。
    pub fn replace(&mut self, old: &str, new: &str) -> Result<()> {
        let old = old.replace('\n', self.ending);
        ensure!(
            self.body.matches(&old).count() == 1,
            "编译表里的这条记录在导入之后被改过，请手工核对"
        );
        self.body = self.body.replacen(&old, &new.replace('\n', self.ending), 1);
        Ok(())
    }

    /// 全部记录的名称，次序就是编号。
    pub fn names(&self, prefix: &str) -> Vec<&str> {
        let words = self
            .body
            .lines()
            .filter_map(|l| l.split_whitespace().next());
        words.filter(|w| w.starts_with(prefix)).collect()
    }

    /// 第 `index` 条记录。模组里会有同名的记录，只能按编号区分。
    pub fn nth(&self, prefix: &str, index: usize) -> Result<&str> {
        let mut starts = vec![];
        let mut at = 0;
        for line in self.body.split_inclusive('\n') {
            let word = line.split_whitespace().next().unwrap_or("");
            if word.starts_with(prefix) {
                starts.push(at);
            }
            at += line.len();
        }
        let start = *starts
            .get(index)
            .with_context(|| format!("编译表没有第 {index} 条记录"))?;
        let end = starts.get(index + 1).copied().unwrap_or(self.body.len());
        Ok(&self.body[start..end])
    }

    /// 原位换掉同名记录，编号不变。
    pub fn overwrite(&mut self, id: &str, record: &str) -> Result<()> {
        let old = self.record(id)?.to_owned();
        let at = self.body.find(&old).context("记录位置无效")?;
        let new = record.replace('\n', self.ending);
        self.body.replace_range(at..at + old.len(), &new);
        Ok(())
    }

    /// 以 `id` 开头的记录，到下一条同前缀的记录为止。
    pub fn record(&self, id: &str) -> Result<&str> {
        let prefix = id.split_inclusive('_').next().unwrap_or(id);
        let mut start = None;
        let mut at = 0;
        for line in self.body.split_inclusive('\n') {
            let word = line.split_whitespace().next().unwrap_or("");
            if let Some(start) = start
                && word.starts_with(prefix)
            {
                return Ok(&self.body[start..at]);
            }
            if start.is_none() && word == id {
                start = Some(at);
            }
            at += line.len();
        }
        let start = start.with_context(|| format!("编译表没有 {id}"))?;
        Ok(&self.body[start..])
    }

    pub fn bytes(&self) -> Vec<u8> {
        let old = self.line.trim();
        let line = self.line.replacen(old, &self.count.to_string(), 1);
        format!("{}{line}{}{}", self.head, self.ending, self.body).into_bytes()
    }
}

/// 从一件现有坐骑复制出新物品，只换编号、名称和模型。
pub(crate) fn mount(base: &str, id: &str, name: &str, mesh: &str) -> Result<String> {
    let (first, rest) = base.split_once('\n').context("物品记录不完整")?;
    let words: Vec<_> = first.split_whitespace().collect();
    let models: usize = words.get(3).context("缺少模型数")?.parse()?;
    let data = words.get(4 + models * 2..).context("物品数据缺失")?;
    ensure!(
        data.first()
            .and_then(|f| f.parse::<u64>().ok())
            .is_some_and(|f| f & 0xff == 1),
        "被复制的物品不是坐骑"
    );
    let label = name.replace(' ', "_");
    let data = data.join(" ");
    Ok(format!(
        " {id} {label} {label} 1  {mesh} 0  {data}\n{}",
        rest.replace('\r', "")
    ))
}

#[test]
fn appends_without_touching_existing_rows() {
    let text = "itemsfile version 3\r\n2\r\n itm_a A A 1 m 0 1 2\r\n 0\r\n0\r\n\r\n itm_b B B 1 n 0 7 2\r\n 0\r\n0\r\n";
    let mut rows = Rows::parse(text.as_bytes(), 1).unwrap();
    assert_eq!(
        rows.record("itm_a").unwrap(),
        " itm_a A A 1 m 0 1 2\r\n 0\r\n0\r\n\r\n"
    );
    let new = mount(rows.record("itm_a").unwrap(), "itm_c", "New One", "mesh").unwrap();
    assert_eq!(rows.push(&new), 2);
    let out = String::from_utf8(rows.bytes()).unwrap();
    assert!(out.starts_with("itemsfile version 3\r\n3\r\n itm_a A A 1 m 0 1 2\r\n"));
    assert!(out.ends_with(" itm_c New_One New_One 1  mesh 0  1 2\r\n 0\r\n0\r\n\r\n"));
    assert!(mount(rows.record("itm_b").unwrap(), "itm_d", "D", "d").is_err());
}

/// Pendor 有两件不同的物品都叫 itm_helmet_knight_helm_black。
#[test]
fn records_with_the_same_name_are_told_apart_by_number() {
    let text = "itemsfile version 3\n3\n itm_a A A 1 m 0 1\n 0\n0\n\n itm_b B B 1 n 0 2\n 0\n0\n\n itm_b C C 1 o 0 3\n 0\n0\n";
    let rows = Rows::parse(text.as_bytes(), 1).unwrap();
    assert_eq!(rows.names("itm_"), ["itm_a", "itm_b", "itm_b"]);
    assert_eq!(
        rows.nth("itm_", 1).unwrap(),
        " itm_b B B 1 n 0 2\n 0\n0\n\n"
    );
    assert_eq!(rows.nth("itm_", 2).unwrap(), " itm_b C C 1 o 0 3\n 0\n0\n");
    assert!(rows.nth("itm_", 3).is_err());
}
