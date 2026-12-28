/*
 * [INPUT]: 解析库给出的中文错误和提示，library.*.tsv 中的对照表
 * [OUTPUT]: 当前语言的写法，命令行参数换成界面上的名称
 * [POS]: 解析库的文字进入界面时的唯一出口，命令行仍显示原文
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{CURRENT, Language};
use std::sync::{LazyLock, atomic::Ordering};

/// 一条提示。`{}` 或 `{名称}` 把原文分成几段固定的文字，中间是每次不同的内容。
struct Phrase {
    pieces: Vec<&'static str>,
    names: Vec<&'static str>,
    target: &'static str,
}

/// 固定的文字，和它们之间占位符的名称。格式说明不属于名称。
fn cut(template: &str) -> (Vec<&str>, Vec<&str>) {
    let (mut pieces, mut names) = (vec![], vec![]);
    let mut rest = template;
    while let Some((before, (name, after))) = rest
        .split_once('{')
        .and_then(|(before, tail)| Some((before, tail.split_once('}')?)))
    {
        pieces.push(before);
        names.push(name.split(':').next().unwrap_or(name));
        rest = after;
    }
    pieces.push(rest);
    (pieces, names)
}

impl Phrase {
    /// 文字符合这条提示时，取出每个占位符的内容。
    fn catch<'a>(&self, text: &'a str) -> Option<Vec<&'a str>> {
        let (first, others) = self.pieces.split_first()?;
        let mut rest = text.strip_prefix(first)?;
        let Some((last, middle)) = others.split_last() else {
            return rest.is_empty().then(Vec::new);
        };
        let mut found = vec![];
        for piece in middle {
            let (value, after) = rest.split_once(piece)?;
            found.push(value);
            rest = after;
        }
        found.push(rest.strip_suffix(last)?);
        Some(found)
    }

    /// 译文按名称取用内容，没有名称的按出现的顺序。
    fn write(&self, values: &[String]) -> String {
        let (pieces, names) = cut(self.target);
        let mut out = String::from(pieces[0]);
        for (i, (name, piece)) in names.iter().zip(&pieces[1..]).enumerate() {
            let named = self.names.iter().position(|n| n == name && !n.is_empty());
            let at = named.or_else(|| name.parse().ok()).unwrap_or(i);
            out.push_str(values.get(at).map_or("", String::as_str));
            out.push_str(piece);
        }
        out
    }
}

/// 固定文字多的排在前面，先匹配更具体的一条。
fn table(rows: &'static str) -> Vec<Phrase> {
    let mut all: Vec<Phrase> = rows
        .lines()
        .filter_map(|row| row.split_once('\t'))
        .map(|(source, target)| {
            let (pieces, names) = cut(source);
            Phrase {
                pieces,
                names,
                target,
            }
        })
        .collect();
    all.sort_by_key(|p| std::cmp::Reverse(p.pieces.iter().map(|s| s.len()).sum::<usize>()));
    all
}

static ENGLISH: LazyLock<Vec<Phrase>> = LazyLock::new(|| table(include_str!("library.en.tsv")));
static CHINESE: LazyLock<Vec<Phrase>> = LazyLock::new(|| table(include_str!("library.zh.tsv")));

fn chinese(text: &str) -> bool {
    text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

fn english(text: &str) -> String {
    rewrite(&ENGLISH, text).replace('、', ", ")
}

fn rewrite(phrases: &[Phrase], text: &str) -> String {
    if !chinese(text) {
        return text.to_owned();
    }
    for phrase in phrases {
        if let Some(values) = phrase.catch(text) {
            let values: Vec<_> = values.iter().map(|v| rewrite(phrases, v)).collect();
            return phrase.write(&values);
        }
    }
    // 名称、位置和原因连在一起时逐段处理
    for mark in ["\n", "  ", " · ", ": ", "、"] {
        if text.contains(mark) {
            let parts = text.split(mark).map(|part| rewrite(phrases, part));
            return parts.collect::<Vec<_>>().join(mark);
        }
    }
    text.to_owned()
}

/// 解析库的一条提示。
pub fn say(text: &str) -> String {
    if CURRENT.load(Ordering::Relaxed) == Language::English as u8 {
        return english(text);
    }
    rewrite(&CHINESE, text)
}

/// 错误和它的全部原因。
pub fn explain(error: &anyhow::Error) -> String {
    let causes = error.chain().map(|cause| say(&cause.to_string()));
    causes.collect::<Vec<_>>().join(": ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{collections::BTreeSet, fs, path::Path};

    /// 源码里的字符串字面量。跳过注释、字符和测试。
    fn literals(source: &str) -> Vec<String> {
        let source = source.split("#[test]").next().unwrap_or_default();
        let source = source.split("#[cfg(test)]").next().unwrap_or_default();
        let mut out = vec![];
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '/' if chars.peek() == Some(&'/') => {
                    chars.find(|c| *c == '\n');
                }
                '/' if chars.peek() == Some(&'*') => {
                    let mut before = ' ';
                    chars.find(|c| std::mem::replace(&mut before, *c) == '*' && *c == '/');
                }
                '\'' if chars.peek() == Some(&'"') => {
                    chars.next();
                }
                '"' => {
                    let mut text = String::new();
                    while let Some(c) = chars.next().filter(|c| *c != '"') {
                        if c == '\\' {
                            text.extend(chars.next().filter(|c| *c == '"'));
                        } else {
                            text.push(c);
                        }
                    }
                    out.push(text);
                }
                _ => {}
            }
        }
        out
    }

    fn sources(folder: &Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
            let path = entry.path();
            let name = entry.file_name().into_string().unwrap();
            let own = ["window", "cli", "update", "main.rs", "tests.rs"];
            if own.contains(&name.as_str()) {
                continue;
            }
            if path.is_dir() {
                sources(&path, out);
            } else if name.ends_with(".rs") {
                out.push(path);
            }
        }
    }

    /// 解析库新增提示后，在 library.en.tsv 里补一行英文。
    #[test]
    fn every_library_message_has_an_english_wording() {
        let rows = include_str!("library.en.tsv").lines();
        let known: BTreeSet<&str> = rows.filter_map(|r| Some(r.split_once('\t')?.0)).collect();
        let mut files = vec![];
        sources(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut files,
        );
        let mut missing = vec![];
        let mut seen = 0;
        for file in files {
            let source = fs::read_to_string(&file).unwrap();
            // 内部断言不会显示给用户
            let shown = source.lines().filter(|l| !l.contains(".expect("));
            let shown = shown.collect::<Vec<_>>().join("\n");
            let texts = literals(&shown).into_iter().filter(|t| chinese(t));
            let texts: Vec<_> = texts.collect();
            seen += texts.len();
            missing.extend(texts.into_iter().filter(|t| !known.contains(t.as_str())));
        }
        assert!(missing.is_empty(), "缺少英文 {missing:#?}");
        assert!(seen >= known.len(), "只找到 {seen} 条提示");
    }

    #[test]
    fn values_and_nested_reasons_survive_the_translation() {
        let read = english;
        assert_eq!(
            read(
                "模型有 67 根骨骼，上限是 64。打开 reduce 可以把影响最小的 3 根并入父骨骼：a、b、c"
            ),
            "The model has 67 bones, the limit is 64. Turn on “Merge extra bones” to merge the 3 with the least effect into their parents: a, b, c"
        );
        assert_eq!(
            read(
                "模型有 67 根骨骼，上限是 64。游戏装有 limits 插件时可以把 max_bones 设为 255，保留全部骨骼。也可以打开 reduce，把影响最小的 3 根并入父骨骼：a、b、c"
            ),
            "The model has 67 bones, the limit is 64. If the game has the limits plugin, turn on “Raise bone limit” to keep them all, up to 255. Or turn on “Merge extra bones” to merge the 3 with the least effect into their parents: a, b, c"
        );
        assert_eq!(
            read("无法读取 D:\\模型\\fox.glb: GLB 缺少数据块"),
            "Cannot read D:\\模型\\fox.glb: The GLB has no data chunk"
        );
        assert_eq!(
            read("动作 fox_walk 的事件 step 不在帧区间里"),
            "Event step of action fox_walk is outside its frame range"
        );
        assert_eq!(
            read("helmet_a · 缺少材质 steel"),
            "helmet_a · material steel is missing"
        );
        assert_eq!(
            read("itm_pistol 的一个触发器用到目标没有的 snd_shot、psys_smoke，没有带上"),
            "A trigger of itm_pistol was left out, the target has no snd_shot, psys_smoke"
        );
        assert_eq!(
            read("trp_guard：目标没有种族 undead，改用第一个种族"),
            "trp_guard: the target has no race undead, the first race is used"
        );
        assert_eq!(
            read(
                "没有认出左手、右手，挂在那里的头盔或武器会出现在身体中间。需要时请指定是哪根骨骼"
            ),
            "Not recognized: left hand, right hand. A helmet or weapon worn there would appear in the middle of the body. Choose the bone if needed"
        );
        // 名称本身是中文时保持原样
        assert_eq!(read("找不到模型 头盔"), "Cannot find model 头盔");
    }
}
