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
    /// 类型和来源编号，到目标编号。
    placed: HashMap<(u8, usize), usize>,
    /// 新内容的来源名称和目标名称。
    names: Vec<(String, String)>,
}

/// 两边的同一张编译表。
struct Sheet {
    kind: u8,
    file: &'static str,
    prefix: &'static str,
    source: Rows,
    rows: Rows,
    bytes: Vec<u8>,
}

/// 要写进目标的一条记录，名称和编号已经定好。
struct Fresh {
    /// 在来源里的编号。
    id: usize,
    from: String,
    to: String,
    at: usize,
}

impl Work<'_> {
    pub fn merge(&mut self) -> Result<()> {
        let wanted = self.req.merge.clone().context("请选择要合并的物品或兵种")?;
        let roster = &self.src.roster;
        let mut troops: Vec<usize> = vec![];
        for id in &wanted.troops {
            let troop = roster.troop_id(id)?;
            if !troops.contains(&troop) {
                troops.push(troop);
            }
        }
        let mut items: BTreeSet<usize> = BTreeSet::new();
        for id in &wanted.items {
            items.insert(roster.item_id(id)?);
        }
        for &troop in &troops {
            items.extend(&roster.troops[troop].inventory);
        }
        let items: Vec<usize> = items.into_iter().collect();
        let label = wanted.label.clone();
        let label = label.unwrap_or_else(|| crate::filename(&self.src.root));
        let mut tables = Tables {
            from: Ids::open(&self.src.root)?,
            to: Ids::open(&self.dst.root)?,
            placed: HashMap::new(),
            names: vec![],
        };
        let mut ledger = self.ledger();
        let mut added = ledger.remove(&label).unwrap_or_default();

        // 物品和兵种会在触发器里互相引用，先定好全部名称和编号，再写内容
        let mut goods = self.sheet(ids::ITEM, "item_kinds1.txt", "itm_")?;
        let new_items = self.assign(&goods, &items, wanted.replace, &mut added, &mut tables)?;
        let mut people = None;
        if !troops.is_empty() {
            let sheet = self.sheet(ids::TROOP, "troops.txt", "trp_")?;
            let new = self.assign(&sheet, &troops, wanted.replace, &mut added, &mut tables)?;
            people = Some((sheet, new));
        }
        if tables.to.pack().is_some() {
            let filled = |s: &Sheet| s.rows.len() > 0;
            ensure!(
                !filled(&goods) && !people.as_ref().is_some_and(|p| filled(&p.0)),
                "这个内容包已经做好，请重新做一个"
            );
            let names = |new: &[Fresh]| new.iter().map(|f| f.to.clone()).collect();
            tables.to.seed(ids::ITEM, names(&new_items));
            let new = people.as_ref().map_or(vec![], |p| names(&p.1));
            tables.to.seed(ids::TROOP, new);
        }

        if !new_items.is_empty() {
            let picked: Vec<usize> = new_items.iter().map(|f| f.id).collect();
            self.copy_items(&picked)?;
            for item in &new_items {
                let row = goods.source.nth(goods.prefix, item.id)?.to_owned();
                let row = self.item_row(&row, &item.to, &mut tables)?;
                self.put(&mut goods, item, &row, &ledger, &label)?;
            }
            self.save(&goods)?;
        }
        if let Some((mut sheet, new)) = people.filter(|p| !p.1.is_empty()) {
            for troop in &new {
                let row = sheet.source.nth(sheet.prefix, troop.id)?.to_owned();
                let row = self.troop_row(&row, &troop.to, &mut tables)?;
                self.put(&mut sheet, troop, &row, &ledger, &label)?;
            }
            self.save(&sheet)?;
        }
        self.languages(&tables.names, tables.to.pack().is_some())?;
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

    fn sheet(&self, kind: u8, file: &'static str, prefix: &'static str) -> Result<Sheet> {
        let bytes =
            fs::read(self.dst.root.join(file)).with_context(|| format!("目标没有 {file}"))?;
        let source =
            fs::read(self.src.root.join(file)).with_context(|| format!("来源没有 {file}"))?;
        Ok(Sheet {
            kind,
            file,
            prefix,
            source: Rows::parse(&source, 1)?,
            rows: Rows::parse(&bytes, 1)?,
            bytes,
        })
    }

    /// 给每条记录定好目标里的名称和编号，返回需要写入的。
    fn assign(
        &mut self,
        sheet: &Sheet,
        picked: &[usize],
        replace: bool,
        added: &mut BTreeMap<String, String>,
        tables: &mut Tables,
    ) -> Result<Vec<Fresh>> {
        let theirs = sheet.source.names(sheet.prefix);
        let mut ours: HashMap<&str, usize> = HashMap::new();
        for (at, name) in sheet.rows.names(sheet.prefix).into_iter().enumerate() {
            ours.entry(name).or_insert(at);
        }
        let mut taken: BTreeSet<String> = BTreeSet::new();
        let mut next = sheet.rows.len();
        let mut fresh = vec![];
        for &id in picked {
            let from = *theirs.get(id).context("来源的编译表与索引不一致")?;
            // 来源里有同名的记录时，后面的记成 itm_x#2
            let same = theirs[..id].iter().filter(|n| **n == from).count();
            let key = match same {
                0 => from.to_owned(),
                n => format!("{from}#{}", n + 1),
            };
            let old = added.get(&key).filter(|n| ours.contains_key(n.as_str()));
            let mut reuse = None;
            if let Some(name) = old.filter(|_| !replace) {
                // 同一个包装过的不再加一份，要更新时用 replace
                let (new, known) = (
                    sheet.source.nth(sheet.prefix, id)?,
                    sheet.rows.record(name)?,
                );
                if !alike(new, known) {
                    self.plan.warnings.insert(format!(
                        "{name} 已经装过，和这次的内容不同。要更新请替换同名内容"
                    ));
                }
                reuse = Some(name.clone());
            } else if !replace && same == 0 && ours.contains_key(from) && sheet.kind == ids::ITEM {
                // 目标已有且完全相同的物品不重复添加
                let new = sheet.source.nth(sheet.prefix, id)?.split_whitespace();
                if new.eq(sheet.rows.record(from)?.split_whitespace()) {
                    reuse = Some(from.to_owned());
                }
            }
            if let Some(name) = reuse {
                let at = ours[name.as_str()];
                tables.placed.insert((sheet.kind, id), at);
                self.map(word(sheet.kind), from, &name, "reuse");
                taken.insert(name);
                continue;
            }
            let to = match old {
                Some(name) => name.clone(),
                None => vacant(from, replace, &taken, |n| ours.contains_key(n)),
            };
            let at = ours.get(to.as_str()).copied().unwrap_or_else(|| {
                next += 1;
                next - 1
            });
            tables.placed.insert((sheet.kind, id), at);
            tables.names.push((from.to_owned(), to.clone()));
            added.insert(key, to.clone());
            taken.insert(to.clone());
            fresh.push(Fresh {
                id,
                from: from.to_owned(),
                to,
                at,
            });
        }
        Ok(fresh)
    }

    fn ledger(&self) -> Ledger {
        let bytes = fs::read(self.dst.root.join("Resource").join(LEDGER)).ok();
        let read = bytes.and_then(|b| serde_json::from_slice(&b).ok());
        read.unwrap_or_default()
    }

    fn save(&mut self, sheet: &Sheet) -> Result<()> {
        self.job.add(
            false,
            sheet.file.into(),
            Some(&digest(&sheet.bytes)),
            Some(sheet.rows.bytes()),
        )
    }

    /// 加在表尾，或在原位替换同名记录。
    fn put(
        &mut self,
        sheet: &mut Sheet,
        new: &Fresh,
        row: &str,
        ledger: &Ledger,
        label: &str,
    ) -> Result<()> {
        let (from, to) = (&new.from, &new.to);
        let kind = word(sheet.kind);
        if new.at < sheet.rows.len() {
            let mut owners = ledger
                .iter()
                .filter(|(who, ids)| *who != label && ids.values().any(|id| id == to));
            if let Some((who, _)) = owners.next() {
                self.plan
                    .warnings
                    .insert(format!("{to} 原来由 {who} 加入，现在换成 {label} 的版本"));
            }
            sheet.rows.overwrite(to, row)?;
            self.map(kind, from, to, "update");
            return Ok(());
        }
        if from != to {
            self.plan
                .warnings
                .insert(format!("目标已有不同的 {from}，新加入的改名为 {to}"));
        }
        self.map(kind, from, to, "insert");
        ensure!(sheet.rows.push(row) == new.at, "编译表的编号不连续");
        Ok(())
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

    fn troop_row(&mut self, row: &str, name: &str, tables: &mut Tables) -> Result<String> {
        let mut lines: Vec<String> = row.lines().map(str::to_owned).collect();
        let mut head: Vec<String> = lines[0].split_whitespace().map(str::to_owned).collect();
        ensure!(head.len() >= 10, "兵种记录不完整");
        name.clone_into(&mut head[0]);
        // 种族按名称对应
        let flags: u64 = head[4].parse()?;
        let race = (flags & 15) as usize;
        let skin = self.src.roster.skins.get(race).map(|s| s.name.as_str());
        let skin = tables.from.race(race).or(skin).map(str::to_owned);
        if let Some(skin) = skin.filter(|_| race > 1) {
            let mut all = self.dst.roster.skins.iter();
            let same = tables
                .to
                .put_race(&skin)
                .or_else(|| all.position(|s| s.name == skin));
            let new = same.filter(|&s| s < 16);
            if new.is_none() {
                self.plan
                    .warnings
                    .insert(format!("{name}：目标没有种族 {skin}，改用第一个种族"));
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
            let placed = tables.placed.get(&(ids::TROOP, old));
            head[slot] = placed.map_or("0".into(), usize::to_string);
        }
        lines[0] = head.join(" ");
        let mut bag: Vec<String> = lines[1].split_whitespace().map(str::to_owned).collect();
        for pair in bag.chunks_mut(2) {
            if let Ok(old) = pair[0].parse::<usize>() {
                let at = tables.placed.get(&(ids::ITEM, old));
                let at = at.context("兵种引用了不存在的物品")?;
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

    /// 两边都有的语言，把名称也带过去。内容包带上来源的全部语言。
    fn languages(&mut self, names: &[(String, String)], packing: bool) -> Result<()> {
        let holder = if packing { &self.src } else { &self.dst };
        let Ok(entries) = fs::read_dir(holder.root.join("languages")) else {
            return Ok(());
        };
        let mut languages: Vec<String> = entries
            .filter_map(|e| Some(e.ok()?.file_name().to_str()?.to_owned()))
            .filter(|name| journal::is_language(name))
            .collect();
        languages.sort();
        for language in languages {
            for (table, prefix) in [("item_kinds.csv", "itm_"), ("troops.csv", "trp_")] {
                let path = format!("languages/{language}/{table}");
                let Ok(source) = fs::read_to_string(self.src.root.join(&path)) else {
                    continue;
                };
                let target = fs::read_to_string(self.dst.root.join(&path)).ok();
                if target.is_none() && !packing {
                    continue;
                }
                let before = target.as_ref().map(|t| digest(t.as_bytes()));
                let target = target.unwrap_or_default();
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
                            if !text.is_empty() && !text.ends_with('\n') {
                                text.push('\n');
                            }
                            text.push_str(&format!("{key}|{value}\n"));
                        }
                    }
                }
                if text != target {
                    self.job
                        .add(false, path, before.as_deref(), Some(text.into_bytes()))?;
                }
            }
        }
        Ok(())
    }
}

const fn word(kind: u8) -> &'static str {
    if kind == ids::ITEM { "item" } else { "troop" }
}

/// 除了名称、模型名和随模组变化的编号，两条记录是否相同。
fn alike(a: &str, b: &str) -> bool {
    let plain = |row: &str| -> Vec<String> {
        let mut lines = row.lines().filter(|l| !l.trim().is_empty());
        let head: Vec<&str> = lines.next().unwrap_or("").split_whitespace().collect();
        if head.first().is_some_and(|id| id.starts_with("itm_")) {
            let models = head.get(3).and_then(|n| n.parse().ok()).unwrap_or(0);
            let rest = head.get(4 + 2usize.saturating_mul(models)..);
            return rest
                .unwrap_or(&[])
                .iter()
                .map(|w| (*w).to_owned())
                .collect();
        }
        // 兵种的第二行是装备编号，之后是属性、熟练度、技能和脸型
        lines
            .skip(1)
            .flat_map(str::split_whitespace)
            .map(str::to_owned)
            .collect()
    };
    plain(a) == plain(b)
}

/// 目标里没人用的名称。替换时沿用原名。
fn vacant(
    id: &str,
    replace: bool,
    taken: &BTreeSet<String>,
    exists: impl Fn(&str) -> bool,
) -> String {
    let free = |name: &str| !exists(name) && !taken.contains(name);
    if free(id) || replace && !taken.contains(id) {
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
