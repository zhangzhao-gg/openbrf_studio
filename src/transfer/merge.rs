/*
 * [INPUT]: 来源模组或内容包里选中的物品和兵种
 * [OUTPUT]: 目标模组表尾的新物品、新兵种，连同模型、贴图和各语言的名称
 * [POS]: 内容合并。只加在表尾，触发器里的编号按名称换到目标模组
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::*;
use crate::{
    brf::family,
    warband::{
        ids::{self, Ids, translate},
        rows::Rows,
    },
};
use std::collections::HashMap;

/// 谁加了哪些物品和兵种。同一个包再装一次，或两个包有同名内容时用来提示。
const LEDGER: &str = "merges.json";

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Merge {
    /// 物品的内部编号，例如 itm_sword。
    pub items: Vec<String>,
    pub troops: Vec<String>,
    /// 目标已有同名物品或兵种时，在原位换成来源的版本。不写时改名后加在表尾。
    pub replace: bool,
    /// 记在合并记录里的名称，省略时用来源文件夹名。
    pub label: Option<String>,
}

/// 内容包的说明，放在包的 pack.json。
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(deny_unknown_fields)]
pub struct Pack {
    pub format: u32,
    pub name: String,
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub license: String,
    #[serde(default)]
    pub items: Vec<String>,
    #[serde(default)]
    pub troops: Vec<String>,
}

impl Merge {
    /// 默认存放模型的资源包名，只用英文、数字、横线和下划线。
    pub fn archive(label: &str) -> String {
        format!("merged_{}.brf", slug(label))
    }
}

fn slug(text: &str) -> String {
    let keep = |c: char| {
        if c.is_ascii_alphanumeric() || "-_".contains(c) {
            c.to_ascii_lowercase()
        } else {
            '_'
        }
    };
    let name: String = text.chars().map(keep).collect();
    match name.trim_matches('_') {
        "" => "merged".into(),
        name => name.to_owned(),
    }
}

impl Pack {
    /// 文件夹里的说明，不是内容包时为空。
    pub fn read(folder: &std::path::Path) -> Result<Option<Self>> {
        let path = folder.join("pack.json");
        if !path.is_file() {
            return Ok(None);
        }
        let pack: Self = serde_json::from_slice(&fs::read(path)?).context("pack.json 格式不对")?;
        ensure!(pack.format == 1, "不认识的内容包版本 {}", pack.format);
        Ok(Some(pack))
    }

    /// 把列出的物品和兵种连同用到的文件写成一个新文件夹，全部完成后才出现在 `out`。
    pub fn write(&self, c: &Catalog, out: &std::path::Path) -> Result<Plan> {
        ensure!(
            !(self.items.is_empty() && self.troops.is_empty()),
            "请选择内容"
        );
        ensure!(!out.exists(), "{} 已存在", out.display());
        let parent = out.parent().filter(|p| !p.as_os_str().is_empty());
        let stage = tempfile::tempdir_in(parent.unwrap_or(std::path::Path::new(".")))?;
        let folder = stage.path().join("pack");
        new_pack(&folder, self)?;
        let (root, game) = c.directories();
        let target = Catalog::open_explicit(&folder, game)?;
        let request = Request {
            create: true,
            archive: format!("{}.brf", slug(&self.name)),
            source: Some(root.to_owned()),
            source_game: game.map(Into::into),
            merge: Some(Merge {
                items: self.items.clone(),
                troops: self.troops.clone(),
                replace: false,
                label: Some(self.name.clone()),
            }),
            ..Request::new(Op::Merge)
        };
        let plan = transfer(&target, &request, None)?;
        let done = transfer(&target, &request, Some(&plan.token))?;
        // 打包过程的撤销记录对使用者没有用
        let history = folder.join("Resource/.openbrf-studio");
        if history.is_dir() {
            fs::rename(&history, stage.path().join("history"))?;
        }
        fs::rename(&folder, out)?;
        Ok(done)
    }
}

/// 内容包名到「来源编号 → 目标编号」。
type Ledger = BTreeMap<String, BTreeMap<String, String>>;

struct Tables {
    from: Ids,
    to: Ids,
    /// 来源名称到目标编号。
    placed: HashMap<String, usize>,
    /// 来源名称到目标名称。
    names: BTreeMap<String, String>,
}

impl Work<'_> {
    pub fn merge(&mut self) -> Result<()> {
        let wanted = self.req.merge.clone().context("请选择要合并的物品或兵种")?;
        let roster = &self.src.roster;
        let mut troops = vec![];
        for id in &wanted.troops {
            troops.push(roster.troop_id(id)?);
        }
        let mut items: BTreeSet<usize> = BTreeSet::new();
        for id in &wanted.items {
            items.insert(roster.item_id(id)?);
        }
        for &troop in &troops {
            items.extend(&roster.troops[troop].inventory);
        }
        // 目标已有且完全相同的物品不重复添加
        let label = wanted.label.clone();
        let label = label.unwrap_or_else(|| crate::filename(&self.src.root));
        let (mut item_rows, item_bytes) = self.rows_of("item_kinds1.txt", 1)?;
        let source_items = fs::read(self.src.root.join("item_kinds1.txt"))?;
        let source_items = Rows::parse(&source_items, 1)?;
        let mut tables = Tables {
            from: Ids::open(&self.src.root)?,
            to: Ids::open(&self.dst.root)?,
            placed: HashMap::new(),
            names: BTreeMap::new(),
        };
        let mut ledger = self.ledger();
        let before = ledger.remove(&label).unwrap_or_default();
        let mut fresh = vec![];
        for id in items {
            let item = &self.src.roster.items[id];
            // 同一个包装过的不再加一份，要更新时用 replace
            if let Some((name, at)) = installed(&before, &item.id, &item_rows)
                && !wanted.replace
            {
                tables.placed.insert(item.id.clone(), at);
                self.map("item", &item.id, name, "reuse");
                continue;
            }
            let known = self.dst.roster.items.iter().find(|i| i.id == item.id);
            if let Some(known) = known.filter(|_| !wanted.replace) {
                let ours = item_rows.record(&item.id)?.split_whitespace();
                let theirs = source_items.record(&item.id)?.split_whitespace();
                if ours.eq(theirs) {
                    tables.placed.insert(item.id.clone(), known.index);
                    self.map("item", &item.id, &item.id, "reuse");
                    continue;
                }
            }
            fresh.push(id);
        }
        if !fresh.is_empty() {
            self.copy_items(&fresh)?;
        }
        let mut added = before.clone();
        for &id in &fresh {
            let item = &self.src.roster.items[id];
            let exists = |name: &str| self.dst.roster.items.iter().any(|i| i.id == name);
            let name = match before.get(&item.id) {
                Some(name) => name.clone(),
                None => vacant(&item.id, wanted.replace, &tables.names, exists),
            };
            let row = self.item_row(source_items.record(&item.id)?, &name, &mut tables)?;
            let at = self.put(&mut item_rows, &item.id, &name, &row, &ledger, &label)?;
            tables.placed.insert(item.id.clone(), at);
            tables.names.insert(item.id.clone(), name.clone());
            added.insert(item.id.clone(), name);
        }
        if !fresh.is_empty() {
            self.save("item_kinds1.txt", &item_bytes, &item_rows)?;
        }
        if !troops.is_empty() {
            self.troops(&troops, &wanted, &label, &mut tables, &ledger, &mut added)?;
        }
        self.languages(&tables.names)?;
        if let Some(pack) = tables.to.pack() {
            let path = self.dst.root.join(ids::FILE);
            let before = fs::read(path)?;
            let after = serde_json::to_vec_pretty(pack)?;
            self.job
                .add(false, ids::FILE.into(), Some(&digest(&before)), Some(after))?;
        }
        ledger.insert(label, added);
        let before = fs::read(self.dst.root.join("Resource").join(LEDGER)).ok();
        let before = before.map(|b| digest(&b));
        self.job.add(
            false,
            format!("Resource/{LEDGER}"),
            before.as_deref(),
            Some(serde_json::to_vec_pretty(&ledger)?),
        )?;
        self.plan.warnings.insert(
            "新内容加在表尾，按固定编号区间查找的脚本看不到它。由模块系统编译的 MOD 重新编译后会丢失"
                .into(),
        );
        Ok(())
    }

    fn ledger(&self) -> Ledger {
        let bytes = fs::read(self.dst.root.join("Resource").join(LEDGER)).ok();
        let read = bytes.and_then(|b| serde_json::from_slice(&b).ok());
        read.unwrap_or_default()
    }

    fn rows_of(&self, file: &str, lines: usize) -> Result<(Rows, Vec<u8>)> {
        let bytes =
            fs::read(self.dst.root.join(file)).with_context(|| format!("目标没有 {file}"))?;
        Ok((Rows::parse(&bytes, lines)?, bytes))
    }

    fn save(&mut self, file: &str, before: &[u8], rows: &Rows) -> Result<()> {
        self.job.add(
            false,
            file.into(),
            Some(&digest(before)),
            Some(rows.bytes()),
        )
    }

    /// 加在表尾，或在原位替换同名记录。返回编号。
    fn put(
        &mut self,
        rows: &mut Rows,
        from: &str,
        to: &str,
        row: &str,
        ledger: &Ledger,
        label: &str,
    ) -> Result<usize> {
        let kind = if to.starts_with("itm_") {
            "item"
        } else {
            "troop"
        };
        let at = rows.position(to);
        if let Some(at) = at {
            let mut owners = ledger
                .iter()
                .filter(|(who, ids)| *who != label && ids.values().any(|id| id == to));
            if let Some((who, _)) = owners.next() {
                self.plan
                    .warnings
                    .insert(format!("{to} 原来由 {who} 加入，现在换成 {label} 的版本"));
            }
            rows.overwrite(to, row)?;
            self.map(kind, from, to, "update");
            return Ok(at);
        }
        if from != to {
            self.plan
                .warnings
                .insert(format!("目标已有不同的 {from}，新加入的改名为 {to}"));
        }
        self.map(kind, from, to, "insert");
        Ok(rows.push(row))
    }

    /// 合并后的模型名。重名时整组会加上同一个前缀。
    fn mesh_name(&self, name: &str) -> String {
        let base = family(name).0;
        let mut pairs = self.plan.mapping.iter().filter(|m| m["kind"] == "mesh");
        let prefix = pairs.find_map(|m| {
            let from = m["from"].as_str()?;
            let to = m["to"].as_str()?;
            let same = family(from).0.eq_ignore_ascii_case(base);
            same.then(|| to.strip_suffix(from)).flatten()
        });
        format!("{}{name}", prefix.unwrap_or(""))
    }

    fn item_row(&mut self, row: &str, name: &str, tables: &mut Tables) -> Result<String> {
        let mut lines = row.lines();
        let first = lines.next().context("物品记录不完整")?;
        let words: Vec<&str> = first.split_whitespace().collect();
        let count: usize = words.get(3).context("缺少模型数")?.parse()?;
        let mut out = format!(" {name} {} {} {count} ", words[1], words[2]);
        let models = words.get(4..4 + count * 2).context("模型数据不完整")?;
        for model in models.as_chunks::<2>().0 {
            out.push_str(&format!(" {} {} ", self.mesh_name(model[0]), model[1]));
        }
        out.push(' ');
        out.push_str(&words[4 + count * 2..].join(" "));
        out.push('\n');

        // 只有特定阵营出售的物品，按名称换成目标的阵营
        let mut lines = lines.filter(|l| !l.trim().is_empty());
        let factions: usize = lines.next().unwrap_or("0").trim().parse()?;
        let mut kept = vec![];
        if factions > 0 {
            for id in lines.next().context("缺少阵营")?.split_whitespace() {
                let coded = (6u64 << 56 | id.parse::<u64>()?).to_string();
                let mut missing = vec![];
                let new = translate(
                    &coded,
                    &mut tables.from,
                    &mut tables.to,
                    &tables.placed,
                    &mut missing,
                );
                if missing.is_empty() {
                    kept.push((new.parse::<u64>()? & ((1 << 56) - 1)).to_string());
                } else {
                    self.plan
                        .warnings
                        .insert(format!("{name}：目标没有阵营 {}", missing.join("、")));
                }
            }
        }
        out.push_str(&format!(" {}\n", kept.len()));
        if !kept.is_empty() {
            out.push_str(&format!(" {}\n", kept.join(" ")));
        }

        let triggers: usize = lines.next().unwrap_or("0").trim().parse()?;
        let mut code = vec![];
        for line in lines.take(triggers) {
            let mut missing = vec![];
            let new = translate(
                line,
                &mut tables.from,
                &mut tables.to,
                &tables.placed,
                &mut missing,
            );
            if missing.is_empty() {
                code.push(new);
            } else {
                self.plan.warnings.insert(format!(
                    "{name} 的一个触发器用到目标没有的 {}，没有带上",
                    missing.join("、")
                ));
            }
        }
        out.push_str(&format!("{}\n", code.len()));
        for line in code {
            out.push_str(&line);
            out.push('\n');
        }
        out.push('\n');
        Ok(out)
    }

    fn troops(
        &mut self,
        picked: &[usize],
        wanted: &Merge,
        label: &str,
        tables: &mut Tables,
        ledger: &Ledger,
        added: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        let (mut rows, bytes) = self.rows_of("troops.txt", 1)?;
        let source = fs::read(self.src.root.join("troops.txt"))?;
        let source = Rows::parse(&source, 1)?;
        // 先定好全部名称和编号，升级关系可以互相引用
        let mut next = rows.len();
        let mut fresh = vec![];
        for &id in picked {
            let old = &self.src.roster.troops[id].id;
            if let Some((name, at)) = installed(added, old, &rows) {
                tables.placed.insert(old.clone(), at);
                if wanted.replace {
                    tables.names.insert(old.clone(), name.to_owned());
                    fresh.push(id);
                } else {
                    self.map("troop", old, name, "reuse");
                }
                continue;
            }
            fresh.push(id);
            let exists = |name: &str| self.dst.roster.troops.iter().any(|t| t.id == name);
            let name = vacant(old, wanted.replace, &tables.names, exists);
            let at = rows.position(&name).unwrap_or_else(|| {
                next += 1;
                next - 1
            });
            tables.placed.insert(old.clone(), at);
            tables.names.insert(old.clone(), name);
        }
        if fresh.is_empty() {
            return Ok(());
        }
        for id in fresh {
            let old = self.src.roster.troops[id].id.clone();
            let name = tables.names[&old].clone();
            let row = self.troop_row(source.record(&old)?, &name, tables)?;
            self.put(&mut rows, &old, &name, &row, ledger, label)?;
            added.insert(old, name);
        }
        self.save("troops.txt", &bytes, &rows)
    }

    fn troop_row(&mut self, row: &str, name: &str, tables: &mut Tables) -> Result<String> {
        let mut lines: Vec<String> = row.lines().map(str::to_owned).collect();
        let mut head: Vec<String> = lines[0].split_whitespace().map(str::to_owned).collect();
        ensure!(head.len() >= 10, "兵种记录不完整");
        name.clone_into(&mut head[0]);
        // 种族按名称对应
        let flags: u64 = head[4].parse()?;
        let race = (flags & 15) as usize;
        let skins = &self.src.roster.skins;
        if let Some(skin) = skins.get(race).filter(|_| race > 1) {
            let same = self
                .dst
                .roster
                .skins
                .iter()
                .position(|s| s.name == skin.name);
            let new = same.filter(|&s| s < 16);
            if new.is_none() {
                self.plan.warnings.insert(format!(
                    "{name}：目标没有种族 {}，改用第一个种族",
                    skin.name
                ));
            }
            head[4] = (flags & !15 | new.unwrap_or(0) as u64).to_string();
        }
        // 据点场景只对原模组有意义
        "0".clone_into(&mut head[5]);
        let mut resolve = |kind: u8, value: &str| -> Result<Option<String>> {
            let coded = (u64::from(kind) << 56 | value.parse::<u64>()?).to_string();
            let mut missing = vec![];
            let new = translate(
                &coded,
                &mut tables.from,
                &mut tables.to,
                &tables.placed,
                &mut missing,
            );
            Ok(match missing.is_empty() {
                true => Some((new.parse::<u64>()? & ((1 << 56) - 1)).to_string()),
                false => None,
            })
        };
        head[7] = match resolve(6, &head[7])? {
            Some(faction) => faction,
            None => {
                self.plan
                    .warnings
                    .insert(format!("{name}：目标没有原来的阵营，改为第一个阵营"));
                "0".into()
            }
        };
        for slot in [8, 9] {
            if head[slot] == "0" {
                continue;
            }
            // 只有一起合并的兵种之间保留升级关系
            let old: usize = head[slot].parse()?;
            let target = self.src.roster.troops.get(old).map(|t| t.id.as_str());
            let placed = target.and_then(|t| tables.placed.get(t));
            head[slot] = placed.map_or("0".into(), usize::to_string);
        }
        lines[0] = head.join(" ");
        let mut bag: Vec<String> = lines[1].split_whitespace().map(str::to_owned).collect();
        for pair in bag.chunks_mut(2) {
            if let Ok(old) = pair[0].parse::<usize>() {
                let item = self
                    .src
                    .roster
                    .items
                    .get(old)
                    .context("兵种引用了不存在的物品")?;
                let at = tables.placed.get(&item.id).context("缺少兵种的物品")?;
                pair[0] = at.to_string();
            }
        }
        lines[1] = format!("  {} ", bag.join(" "));
        let mut out = lines.join("\n");
        out.push('\n');
        if !out.ends_with("\n\n") {
            out.push('\n');
        }
        Ok(out)
    }

    /// 两边都有的语言，把名称也带过去。
    fn languages(&mut self, names: &BTreeMap<String, String>) -> Result<()> {
        let folder = self.dst.root.join("languages");
        let Ok(entries) = fs::read_dir(&folder) else {
            return Ok(());
        };
        let mut languages: Vec<String> = entries
            .filter_map(|e| Some(e.ok()?.file_name().to_str()?.to_owned()))
            .collect();
        languages.sort();
        for language in languages {
            for (table, prefix) in [("item_kinds.csv", "itm_"), ("troops.csv", "trp_")] {
                let path = format!("languages/{language}/{table}");
                let (Ok(source), Ok(target)) = (
                    fs::read_to_string(self.src.root.join(&path)),
                    fs::read_to_string(self.dst.root.join(&path)),
                ) else {
                    continue;
                };
                let lines: HashMap<&str, &str> = source
                    .trim_start_matches('\u{feff}')
                    .lines()
                    .filter_map(|l| l.split_once('|'))
                    .collect();
                let known: BTreeSet<&str> = target
                    .lines()
                    .filter_map(|l| Some(l.split_once('|')?.0))
                    .collect();
                let mut text = target.clone();
                for (old, new) in names.iter().filter(|(old, _)| old.starts_with(prefix)) {
                    // 复数写成 trp_xxx_pl
                    for tail in ["", "_pl"] {
                        let key = format!("{new}{tail}");
                        if let Some(value) = lines.get(format!("{old}{tail}").as_str())
                            && !known.contains(key.as_str())
                        {
                            if !text.ends_with('\n') {
                                text.push('\n');
                            }
                            text.push_str(&format!("{key}|{value}\n"));
                        }
                    }
                }
                if text != target {
                    self.job.add(
                        false,
                        path,
                        Some(&digest(target.as_bytes())),
                        Some(text.into_bytes()),
                    )?;
                }
            }
        }
        Ok(())
    }
}

/// 这个包以前加进来的记录，现在的名称和编号。
fn installed<'a>(
    added: &'a BTreeMap<String, String>,
    id: &str,
    rows: &Rows,
) -> Option<(&'a str, usize)> {
    let name = added.get(id)?;
    Some((name, rows.position(name)?))
}

/// 目标里没人用的名称。替换时沿用原名。
fn vacant(
    id: &str,
    replace: bool,
    taken: &BTreeMap<String, String>,
    exists: impl Fn(&str) -> bool,
) -> String {
    let free = |name: &str| !exists(name) && !taken.values().any(|t| t == name);
    if replace || free(id) {
        return id.to_owned();
    }
    let mut n = 2;
    loop {
        let name = format!("{id}_{n}");
        if free(&name) {
            return name;
        }
        n += 1;
    }
}

/// 建一个空的内容包文件夹，之后把物品和兵种合并进去。
fn new_pack(folder: &std::path::Path, info: &Pack) -> Result<()> {
    ensure!(!folder.exists(), "{} 已存在", folder.display());
    fs::create_dir_all(folder.join("Resource"))?;
    fs::create_dir(folder.join("Textures"))?;
    let write = |name: &str, text: String| fs::write(folder.join(name), text);
    write(
        "module.ini",
        "module_name = pack\nscan_module_textures = 1\n".into(),
    )?;
    write("item_kinds1.txt", "itemsfile version 3\n0\n".into())?;
    write("troops.txt", "troopsfile version 2\n0 \n".into())?;
    write(ids::FILE, "{}".into())?;
    write("pack.json", serde_json::to_string_pretty(info)?)?;
    Ok(())
}

/// 复制出一个新模组，合并内容时原模组不动。返回复制的字节数。
pub fn new_module(from: &std::path::Path, to: &std::path::Path) -> Result<u64> {
    ensure!(!to.exists(), "{} 已存在", to.display());
    ensure!(from.join("module.ini").is_file(), "来源不是模组文件夹");
    let inside = to.parent().and_then(|p| p.canonicalize().ok());
    let inside = inside.context("新模组所在的文件夹不存在")?;
    ensure!(
        !inside.starts_with(from.canonicalize()?),
        "不能放在原模组里面"
    );
    fn copy(from: &std::path::Path, to: &std::path::Path) -> Result<u64> {
        fs::create_dir(to)?;
        let mut size = 0;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            let target = to.join(entry.file_name());
            // 撤销记录属于原模组
            if entry.file_name() == ".openbrf-studio" {
                continue;
            }
            if kind.is_dir() {
                size += copy(&entry.path(), &target)?;
            } else if kind.is_file() {
                size += fs::copy(entry.path(), target)?;
            }
        }
        Ok(size)
    }
    copy(from, to)
}
