/*
 * [INPUT]: 公开的真实 MOD
 * [OUTPUT]: 合并后的物品和兵种与来源按名称逐项一致，原有内容不动，能重复执行和撤销
 * [POS]: 内容合并、内容包和模组副本的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
#[path = "support/module.rs"]
mod module;

use module::{apply, changed, sample, snapshot, undo, writable};
use openbrf_studio::{
    Catalog,
    transfer::{Request, transfer},
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn text(root: &Path, file: &str) -> String {
    String::from_utf8_lossy(&fs::read(root.join(file)).unwrap()).into_owned()
}

/// 编译表里每条记录的名称，次序就是脚本用的编号。记录以行首的前缀辨认。
fn names(root: &Path, file: &str, prefix: &str) -> Vec<String> {
    let all = text(root, file);
    let words = all.lines().filter_map(|l| l.split_whitespace().next());
    words
        .filter(|w| w.starts_with(prefix))
        .map(str::to_owned)
        .collect()
}

/// 脚本里带类型的数字，高 8 位是类型。取自模块系统 header_common.py 的 tag_*。
const TAGS: [(u64, &str, &str); 8] = [
    (4, "item_kinds1.txt", "itm_"),
    (5, "troops.txt", "trp_"),
    (6, "factions.txt", "fac_"),
    (14, "particle_systems.txt", "psys_"),
    (15, "scene_props.txt", "spr_"),
    (16, "sounds.txt", "snd_"),
    (20, "meshes.txt", "mesh_"),
    (24, "tableau_materials.txt", "tab_"),
];

struct Decoder(HashMap<u64, Vec<String>>);

impl Decoder {
    fn new(root: &Path) -> Self {
        let tables = TAGS.iter().filter(|(_, file, _)| root.join(file).is_file());
        Self(
            tables
                .map(|(tag, file, prefix)| (*tag, names(root, file, prefix)))
                .collect(),
        )
    }
    /// 把引用换成名称，其他数字照原样。
    fn line(&self, line: &str) -> Vec<String> {
        let word = |w: &str| {
            let value: u64 = w.parse().ok()?;
            let table = self.0.get(&(value >> 56))?;
            Some(
                table
                    .get((value & 0x00ff_ffff_ffff_ffff) as usize)
                    .cloned()
                    .unwrap_or_else(|| "?".into()),
            )
        };
        line.split_whitespace()
            .map(|w| word(w).unwrap_or_else(|| w.to_owned()))
            .collect()
    }
}

/// 一条记录的全部行，从名称所在行到下一条记录之前，去掉空行。
fn record<'a>(all: &'a str, name: &str, prefix: &str) -> Vec<&'a str> {
    let first = |l: &str| l.split_whitespace().next().unwrap_or("").to_owned();
    let mut lines = all.lines().skip_while(|l| first(l) != name);
    let head = lines.next().unwrap_or_else(|| panic!("没有 {name}"));
    let rest = lines.take_while(|l| !first(l).starts_with(prefix));
    std::iter::once(head)
        .chain(rest.filter(|l| !l.trim().is_empty()))
        .collect()
}

fn request(source: &Path, wanted: Value) -> Request {
    serde_json::from_value(json!({
        "op": "merge", "archive": "arrivals.brf", "create": true, "source": source, "merge": wanted
    }))
    .unwrap()
}

/// 来源名称 → 目标名称。没有改名的保持原样。
fn renamed(plan: &Value, kind: &str) -> BTreeMap<String, String> {
    let rows = plan["mapping"].as_array().unwrap().iter();
    let rows = rows.filter(|m| m["kind"] == kind);
    rows.map(|m| {
        (
            m["from"].as_str().unwrap().into(),
            m["to"].as_str().unwrap().into(),
        )
    })
    .collect()
}

/// 合并一批物品和一个兵种，逐项核对。
fn merges_cleanly(from: &str, into: &str) {
    let Some(source) = sample(&format!("corpus/{from}"), from) else {
        return;
    };
    let Some(dir) = writable(into) else { return };
    let root = dir.path();
    let before = snapshot(root);
    let a = Catalog::open(&source, None).unwrap();
    let own = |item: &openbrf_studio::warband::Item| {
        let mut parts = item.models.iter().flat_map(|m| &m.parts).peekable();
        parts.peek().is_some()
            && parts.all(|&p| a.summary.archives[a.meshes[p].source].origin == "mod")
    };
    // 自带模型的物品，有触发器的优先
    let source_items = text(&source, "item_kinds1.txt");
    let triggers = |id: &str| {
        record(&source_items, id, "itm_")
            .iter()
            .skip(1)
            .filter(|l| l.split_whitespace().count() > 3)
            .count()
    };
    // 没有本体时，用到本体材质的内容不能合并，这里只取能单独合并的
    let b = Catalog::open(root, None).unwrap();
    let why = std::cell::RefCell::new(vec![]);
    let fits = |wanted: Value| {
        let result = transfer(&b, &request(&source, wanted), None);
        why.borrow_mut()
            .extend(result.as_ref().err().map(|e| format!("{e:#}")));
        result.is_ok()
    };
    let mut items: Vec<_> = a.roster.items.iter().filter(|i| own(i)).collect();
    items.sort_by_key(|i| std::cmp::Reverse(triggers(&i.id)));
    let items: Vec<_> = items
        .into_iter()
        .take(40)
        .filter(|i| fits(json!({"items": [&i.id]})))
        .take(8)
        .collect();
    assert!(
        items.len() >= 3,
        "{from} 能单独合并的物品太少：{:?}",
        why.borrow()
    );
    let mut troops = a.roster.troops.iter();
    let troop = troops.find(|t| t.inventory.len() > 1 && fits(json!({"troops": [&t.id]})));
    let troop = troop.expect("没有能单独合并的兵种");
    let wanted =
        json!({"items": items.iter().map(|i| &i.id).collect::<Vec<_>>(), "troops": [&troop.id]});
    let plan = json!(apply(&b, &request(&source, wanted.clone())).unwrap());
    let warnings = plan["warnings"].to_string();

    // 原有条目的编号和内容都不变，新的在后面
    for (file, prefix) in [("item_kinds1.txt", "itm_"), ("troops.txt", "trp_")] {
        let old = String::from_utf8_lossy(&before[file]).into_owned();
        let new = text(root, file);
        let body = |t: &str| {
            t.split_once('\n')
                .unwrap()
                .1
                .split_once('\n')
                .unwrap()
                .1
                .trim_end()
                .to_owned()
        };
        assert!(body(&new).starts_with(&body(&old)), "{file} 的原有内容变了");
        let count: usize = new.lines().nth(1).unwrap().trim().parse().unwrap();
        assert_eq!(count, names(root, file, prefix).len(), "{file} 开头的数量");
    }

    let (there, here) = (Decoder::new(&source), Decoder::new(root));
    let target_items = text(root, "item_kinds1.txt");
    let (map, troops) = (renamed(&plan, "item"), renamed(&plan, "troop"));
    let back: HashMap<_, _> = map.iter().map(|(a, b)| (b.as_str(), a.as_str())).collect();
    let mut carried = 0;
    for item in &items {
        let new = map.get(&item.id).unwrap_or(&item.id);
        let (x, y) = (
            record(&source_items, &item.id, "itm_"),
            record(&target_items, new, "itm_"),
        );
        let (first, second): (Vec<_>, Vec<_>) = (
            x[0].split_whitespace().collect(),
            y[0].split_whitespace().collect(),
        );
        // 前四项是名称和模型数，接着是模型，其余是属性
        let models = 4 + 2 * first[3].parse::<usize>().unwrap();
        assert_eq!(first[1..4], second[1..4], "{new}");
        assert_eq!(first[models..], second[models..], "{new} 的属性");
        let missing = warnings.contains(&format!("{new} 的一个触发器"));
        if !missing {
            let decode = |d: &Decoder, rows: &[&str]| {
                rows.iter()
                    .map(|l| d.line(l))
                    .filter(|w| w.len() > 3)
                    .collect::<Vec<_>>()
            };
            let mut theirs = decode(&there, &x[1..]);
            for word in theirs.iter_mut().flatten() {
                if let Some(name) = map.get(word) {
                    word.clone_from(name);
                }
            }
            let ours = decode(&here, &y[1..]);
            assert_eq!(theirs, ours, "{new} 的触发器");
            carried += ours.len();
        }
    }
    if items.iter().any(|i| triggers(&i.id) > 0) && !warnings.contains("一个触发器") {
        assert!(carried > 0, "没有带上任何触发器");
    }

    // 兵种身上的每件物品，换成名称后与来源相同
    let new = troops.get(&troop.id).unwrap_or(&troop.id);
    let source_troops = text(&source, "troops.txt");
    let target_troops = text(root, "troops.txt");
    let bag = |rows: &[&str], items: &[String]| -> Vec<String> {
        let slots: Vec<i64> = rows[1]
            .split_whitespace()
            .map(|w| w.parse().unwrap())
            .collect();
        let used = slots.as_chunks::<2>().0.iter().filter(|s| s[0] >= 0);
        used.map(|s| items[s[0] as usize].clone()).collect()
    };
    let (x, y) = (
        record(&source_troops, &troop.id, "trp_"),
        record(&target_troops, new, "trp_"),
    );
    let theirs = bag(&x, &names(&source, "item_kinds1.txt", "itm_"));
    let ours: Vec<_> = bag(&y, &names(root, "item_kinds1.txt", "itm_"));
    let ours: Vec<_> = ours
        .iter()
        .map(|n| back.get(n.as_str()).map_or(n.clone(), |s| (*s).to_owned()))
        .collect();
    assert_eq!(theirs, ours, "{new} 的装备");
    // 属性、熟练度、技能和脸型
    assert_eq!(x[2..], y[2..], "{new}");

    // 每件新物品的模型都在
    let c = Catalog::open(root, None).unwrap();
    for item in &items {
        let new = map.get(&item.id).unwrap_or(&item.id);
        let item = c.roster.items.iter().find(|i| i.id == *new).unwrap();
        assert!(
            item.models.iter().all(|m| !m.parts.is_empty()),
            "{new} 缺少模型"
        );
    }

    // 再装一次什么都不变
    let once = snapshot(root);
    let mut again = request(&source, wanted);
    again.create = false;
    apply(&c, &again).unwrap();
    assert_eq!(
        changed(&once, &snapshot(root)),
        Vec::<String>::new(),
        "重复合并改动了文件"
    );
    undo(root);
    assert_eq!(
        changed(&before, &snapshot(root)),
        Vec::<String>::new(),
        "撤销后没有还原"
    );
}

#[test]
fn undead_calradia_joins_gekokujo() {
    merges_cleanly("undead-calradia", "gekokujo");
}
#[test]
fn eighteen_sixty_six_joins_pendor() {
    merges_cleanly("1866", "pendor");
}

/// 有的内容用到本体的模型，设置了游戏目录才能搬。
fn game() -> Option<PathBuf> {
    std::env::var_os("WARBAND_DIR").map(PathBuf::from)
}

fn tool(root: &Path, args: &[&str]) -> Value {
    let game = game();
    let game = game.iter().flat_map(|g| ["--game".as_ref(), g.as_os_str()]);
    let out = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
        .args(["--module", root.to_str().unwrap(), "--json"])
        .args(game)
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}：{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// 内容包可以离开原模组单独分发，装进别的模组与直接合并的结果相同。
#[test]
fn a_pack_carries_everything_it_needs() {
    let Some(source) = sample("corpus/undead-calradia", "undead-calradia") else {
        return;
    };
    let (Some(direct), Some(packed)) = (writable("gekokujo"), writable("gekokujo")) else {
        return;
    };
    let a = Catalog::open(&source, None).unwrap();
    let own = |i: &&openbrf_studio::warband::Item| {
        i.models
            .iter()
            .flat_map(|m| &m.parts)
            .any(|&p| a.summary.archives[a.meshes[p].source].origin == "mod")
    };
    let id = &a.roster.items.iter().find(own).unwrap().id;
    let out = tempfile::tempdir().unwrap();
    let pack = out.path().join("kit");
    let pack_path = pack.to_str().unwrap();
    tool(
        &source,
        &[
            "pack",
            "--out",
            pack_path,
            "--name",
            "kit",
            "--license",
            "GPL-3.0",
            "--item",
            id,
        ],
    );
    let info: Value = serde_json::from_slice(&fs::read(pack.join("pack.json")).unwrap()).unwrap();
    assert_eq!(
        (&info["name"], &info["license"], &info["items"][0]),
        (&json!("kit"), &json!("GPL-3.0"), &json!(id))
    );
    assert!(!pack.join("Resource/.openbrf-studio").exists());

    let merge = |root: &Path, args: &[&str]| {
        let token = tool(root, args)["token"].as_str().unwrap().to_owned();
        tool(root, &[args, &["--apply", &token]].concat());
    };
    merge(packed.path(), &["merge", "--from", pack_path]);
    merge(
        direct.path(),
        &["merge", "--from", source.to_str().unwrap(), "--item", id],
    );
    assert_eq!(
        text(packed.path(), "item_kinds1.txt"),
        text(direct.path(), "item_kinds1.txt")
    );
}

/// 第 `index` 条记录，同名的记录只能按编号取。
fn nth<'a>(all: &'a str, prefix: &str, index: usize) -> Vec<&'a str> {
    let starts = |l: &str| {
        l.split_whitespace()
            .next()
            .is_some_and(|w| w.starts_with(prefix))
    };
    let mut seen = 0;
    let own = all.lines().filter(|l| {
        seen += usize::from(starts(l));
        seen == index + 1 && !l.trim().is_empty()
    });
    own.collect()
}

/// 触发器里的引用换成名称。
fn triggers(d: &Decoder, rows: &[&str]) -> Vec<Vec<String>> {
    let lines = rows[1..].iter().map(|l| d.line(l));
    lines.filter(|w| w.len() > 3).collect()
}

fn merge(root: &Path, args: &[&str]) -> Value {
    let args = [&["merge"], args].concat();
    let token = tool(root, &args)["token"].as_str().unwrap().to_owned();
    tool(root, &[&args[..], &["--apply", &token]].concat())
}

/// 触发器互相引用的两本书，直接合并和经过内容包都要指向搬过去的那两本。
#[test]
fn items_that_name_each_other_still_do_after_the_move() {
    const BOOKS: [&str; 2] = ["itm_book_f", "itm_book_f_open"];
    let Some(source) = sample("corpus/persistent-kingdoms", "persistent-kingdoms") else {
        return;
    };
    if game().is_none() {
        return println!("跳过，书的模型在本体里，设置 WARBAND_DIR 后再测");
    }
    let there = Decoder::new(&source);
    let all = text(&source, "item_kinds1.txt");
    let kit = tempfile::tempdir().unwrap();
    let kit = kit.path().join("kit");
    let list = BOOKS.map(|b| ["--item", b]).concat();
    let pack = ["pack", "--name", "kit", "--out", kit.to_str().unwrap()];
    tool(&source, &[&pack[..], &list].concat());
    for (origin, list) in [(&source, &list[..]), (&kit, &[][..])] {
        let target = writable("gekokujo").unwrap();
        let from = ["--from", origin.to_str().unwrap()];
        merge(target.path(), &[&from[..], list].concat());
        let new = text(target.path(), "item_kinds1.txt");
        let here = Decoder::new(target.path());
        for book in BOOKS {
            let wanted = triggers(&there, &record(&all, book, "itm_"));
            assert!(wanted.iter().flatten().any(|w| BOOKS.contains(&w.as_str())));
            let own = triggers(&here, &record(&new, book, "itm_"));
            assert_eq!(own, wanted, "{book} 来自 {}", origin.display());
        }
    }
}

#[test]
fn a_pack_remembers_the_race_of_a_troop() {
    let (Some(source), Some(dir)) = (
        sample("corpus/undead-calradia", "undead-calradia"),
        writable("undead-calradia"),
    ) else {
        return;
    };
    let race = |rows: &[&str]| {
        rows[0]
            .split_whitespace()
            .nth(4)
            .unwrap()
            .parse::<u64>()
            .unwrap()
            & 15
    };
    let all = text(&source, "troops.txt");
    let ids = names(&source, "troops.txt", "trp_");
    let out = tempfile::tempdir().unwrap();
    let packed = ids
        .iter()
        .filter(|id| race(&record(&all, id, "trp_")) > 1)
        .find(|id| {
            let kit = out.path().join(id.as_str());
            let args = [
                "pack",
                "--name",
                "kit",
                "--out",
                kit.to_str().unwrap(),
                "--troop",
                id,
            ];
            let done = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
                .args(["--module", source.to_str().unwrap(), "--json"])
                .args(args)
                .output()
                .unwrap();
            done.status.success()
        });
    let Some(id) = packed else {
        return println!("跳过，异族兵种都要用到本体的资源");
    };
    let kit = out.path().join(id);
    merge(dir.path(), &["--from", kit.to_str().unwrap()]);
    let new = text(dir.path(), "troops.txt");
    let last = names(dir.path(), "troops.txt", "trp_").len() - 1;
    let wanted = race(&record(&all, id, "trp_"));
    assert_eq!(race(&nth(&new, "trp_", last)), wanted, "{id}");
}

#[test]
fn a_cloned_module_is_complete_and_leaves_the_original_alone() {
    let Some(dir) = writable("gekokujo") else {
        return;
    };
    let before = snapshot(dir.path());
    let out = tempfile::tempdir().unwrap();
    let copy = out.path().join("Copy");
    tool(dir.path(), &["clone", "--out", copy.to_str().unwrap()]);
    assert_eq!(changed(&before, &snapshot(&copy)), Vec::<String>::new());
    assert_eq!(
        changed(&before, &snapshot(dir.path())),
        Vec::<String>::new()
    );
}
