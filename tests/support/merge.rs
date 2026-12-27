/*
 * [INPUT]: 窗口测试入口、gekokujo 的可写副本和 undead-calradia
 * [OUTPUT]: 粘贴时带上定义、改名与替换、内容包的制作和安装、MOD 副本的端到端测试
 * [POS]: 物品和兵种合并的窗口回归，由 tests/window.rs 调用
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    Catalog, Copy, Headless, Path, PathBuf, Start, Value, chinese, confirm, contents, json, more,
    picture::Pictures, required, start, window,
};
use openbrf_studio::{
    transfer::{Merge, Op, Request, transfer},
    warband::{Item, Troop},
};
use std::fs;

/// 另一个真实 MOD，只读。
fn neighbour(corpus: &Path) -> Option<PathBuf> {
    let source = corpus.with_file_name("undead-calradia");
    if !source.join("module.ini").is_file() {
        assert!(
            !required().contains("undead-calradia"),
            "缺少语料，先运行 scripts/corpus.sh undead-calradia"
        );
        println!("跳过，运行 scripts/corpus.sh undead-calradia 后再测");
        return None;
    }
    Some(source)
}

/// 语料没有本体，用到本体材质的内容不能合并，先试算一次。
fn fits(target: &Catalog, source: &Path, items: &[&str], troops: &[&str], replace: bool) -> bool {
    transfer(target, &request(source, items, troops, replace), None).is_ok()
}

fn request(source: &Path, items: &[&str], troops: &[&str], replace: bool) -> Request {
    let own = |ids: &[&str]| ids.iter().map(|id| (*id).to_owned()).collect();
    Request {
        create: true,
        archive: "arrivals.brf".into(),
        source: Some(source.to_owned()),
        merge: Some(Merge {
            items: own(items),
            troops: own(troops),
            replace,
            label: None,
        }),
        ..Request::new(Op::Merge)
    }
}

/// 自带模型、能单独合并的物品。
fn portable<'a>(a: &'a Catalog, target: &Catalog, source: &Path) -> &'a Item {
    let own = |i: &&Item| {
        let mut parts = i.models.iter().flat_map(|m| &m.parts).peekable();
        parts.peek().is_some()
            && parts.all(|&p| a.summary.archives[a.meshes[p].source].origin == "mod")
    };
    let mut items = a.roster.items.iter().filter(own);
    items
        .find(|i| fits(target, source, &[&i.id], &[], false))
        .expect("没有能单独合并的物品")
}

/// 目标也有、改名后能合并的兵种。
fn namesake<'a>(a: &'a Catalog, target: &Catalog, source: &Path) -> &'a Troop {
    let has = |id: &String| target.roster.items.iter().any(|i| i.id == *id);
    // 模型齐全，或目标可能已有同一件物品。试算较慢，先排除其余的
    let usable = |&i: &usize| {
        let item = &a.roster.items[i];
        has(&item.id) || item.models.iter().all(|m| !m.parts.is_empty())
    };
    let known = |t: &&Troop| {
        let mut all = target.roster.troops.iter();
        t.inventory.len() > 1 && t.inventory.iter().all(usable) && all.any(|o| o.id == t.id)
    };
    let mut shared = a.roster.troops.iter().filter(known);
    shared
        .find(|t| fits(target, source, &[], &[&t.id], false))
        .expect("没有能合并的同名兵种")
}

fn open(module: &Path) -> (Headless, Pictures) {
    let start = Start {
        module: Some(module.to_owned()),
        ..Start::default()
    };
    Pictures::open(window(start, "zh-CN"))
}

fn paste(app: &mut Headless) {
    app.press_key("mod+v").unwrap();
    app.wait_for("text:完整粘贴到资源包").unwrap();
}

fn names<T>(all: &[T], id: impl Fn(&T) -> &String) -> Vec<String> {
    all.iter().map(|one| id(one).clone()).collect()
}

/// 粘贴一件装备并带上定义，属性与来源相同，原有编号不变。
pub(super) fn gear_is_pasted_with_its_definition(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let (a, b) = (Catalog::open(&source, None).unwrap(), copy.open());
    let item = portable(&a, &b, &source);
    let original = copy.files();
    let mut from = start(&source, Some(json!({"page": "item", "id": item.index})));
    more(&mut from, "编辑与迁移 > 完整复制");
    from.wait_for("text:/已完整复制/").unwrap();
    drop(from);

    let (mut app, pictures) = open(&copy.root);
    paste(&mut app);
    assert!(!app.shows("替换同名内容"));
    app.press("id:dialog >> text:连同物品定义").unwrap();
    app.wait_for("id:dialog >> text:替换同名内容").unwrap();
    assert!(!app.shows("连同物品和兵种定义"), "只复制装备时没有兵种");
    pictures.take(&mut app, "merge-form");
    app.press("text:预览变更").unwrap();
    app.wait_for(&format!("id:review >> text:/{}/", item.id))
        .unwrap();
    app.wait_for("id:review >> text:物品 · 新增").unwrap();
    assert!(copy.files() == original, "预览不能改动文件");
    pictures.take(&mut app, "merge-review");
    confirm(&mut app);

    let c = copy.open();
    let (old, new) = (&b.roster.items, &c.roster.items);
    let ids = names(new, |i| &i.id);
    assert_eq!(ids[..old.len()], names(old, |i| &i.id));
    let [added] = &new[old.len()..] else {
        panic!("应当只多一件物品");
    };
    assert_eq!(
        (added.kind, added.price, added.weight, added.armor),
        (item.kind, item.price, item.weight, item.armor)
    );
    assert!(added.models.iter().all(|m| !m.parts.is_empty()));
    // 写入后停在新物品上
    app.press("label:详情").unwrap();
    app.wait_for(&format!("id:inspector >> text:{}", added.id))
        .unwrap();
    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

/// 目标没有触发器用到的声音时，核对页写明没有带上。语料的手枪用本体的模型，需要 WARBAND_DIR。
pub(super) fn dropped_triggers_are_listed(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let a = Catalog::open(&source, None).unwrap();
    if !a.summary.game_found {
        return println!("跳过，设置 WARBAND_DIR 后再测");
    }
    let mut items = a.roster.items.iter();
    let pistol = items.find(|i| i.id == "itm_flintlock_pistol").unwrap();
    let mut from = start(&source, Some(json!({"page": "item", "id": pistol.index})));
    more(&mut from, "编辑与迁移 > 完整复制");
    from.wait_for("text:/已完整复制/").unwrap();
    drop(from);
    let original = copy.files();
    let (mut app, pictures) = open(&copy.root);
    paste(&mut app);
    app.press("id:dialog >> text:连同物品定义").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:/的一个触发器用到目标没有的 .*snd_pistol_shot/")
        .unwrap();
    pictures.take(&mut app, "merge-trigger");
    assert!(copy.files() == original, "预览不能改动文件");
}

/// 同名的兵种改名后加入，打开替换时留在原来的编号。
pub(super) fn a_troop_is_renamed_or_replaces_its_namesake(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let (a, b) = (Catalog::open(&source, None).unwrap(), copy.open());
    let troop = namesake(&a, &b, &source);
    let place = b.roster.troops.iter().position(|t| t.id == troop.id);
    let mut from = start(&source, Some(json!({"page": "troop", "id": troop.index})));
    more(&mut from, "编辑与迁移 > 选择要复制的装备…");
    app_copy(&mut from);
    drop(from);

    let original = copy.files();
    let (mut app, pictures) = open(&copy.root);
    paste(&mut app);
    app.press("id:dialog >> text:连同物品定义").unwrap();
    app.press("id:dialog >> text:连同物品和兵种定义").unwrap();
    app.wait_for("id:dialog >> text:兵种带上他的全部库存。")
        .unwrap();
    app.press("text:预览变更").unwrap();
    let renamed = format!("{} → {0}_2", troop.id);
    app.wait_for(&format!("id:review >> text:{renamed}"))
        .unwrap();
    pictures.take(&mut app, "merge-troop");
    confirm(&mut app);
    let c = copy.open();
    let new = c.roster.troops.last().unwrap();
    assert_eq!(new.id, format!("{}_2", troop.id));
    // 目标没有中文名称表，按属性比较
    let wears = |c: &Catalog, t: &Troop| -> Vec<_> {
        let items = t.inventory.iter().map(|&i| &c.roster.items[i]);
        items
            .map(|i| (i.kind, i.price, i.weight, i.armor))
            .collect()
    };
    assert_eq!(wears(&c, new), wears(&a, troop));
    assert_eq!(new.level, troop.level);

    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");

    if !fits(&b, &source, &[], &[&troop.id], true) {
        return println!("设置 WARBAND_DIR 后还会核对替换兵种");
    }
    paste(&mut app);
    app.press("id:dialog >> text:连同物品和兵种定义").unwrap();
    app.press("id:dialog >> text:替换同名内容").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:兵种 · 修改").unwrap();
    confirm(&mut app);
    let c = copy.open();
    assert_eq!(c.roster.troops.len(), b.roster.troops.len());
    let replaced = &c.roster.troops[place.unwrap()];
    assert_eq!(replaced.id, troop.id);
    assert_eq!(wears(&c, replaced), wears(&a, troop));
}

/// 以前合并过的物品在目标里调过价格，打开替换时在原来的编号上换回来源的版本。
pub(super) fn gear_replaces_its_namesake(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let a = Catalog::open(&source, None).unwrap();
    let item = portable(&a, &copy.open(), &source);
    let first = request(&source, &[&item.id], &[], false);
    let b = copy.open();
    let plan = transfer(&b, &first, None).unwrap();
    transfer(&b, &first, Some(&plan.token)).unwrap();
    let table = copy.root.join("item_kinds1.txt");
    let text = String::from_utf8(fs::read(&table).unwrap()).unwrap();
    let old = text
        .lines()
        .find(|l| l.split_whitespace().next() == Some(&item.id));
    let old = old.unwrap();
    let mut words: Vec<&str> = old.split(' ').collect();
    let price = item.price.to_string();
    let at = words.iter().rposition(|w| *w == price).unwrap();
    words[at] = "7777";
    fs::write(&table, text.replace(old, &words.join(" "))).unwrap();
    let b = copy.open();
    let place = b.roster.items.iter().position(|i| i.id == item.id).unwrap();
    assert_eq!(b.roster.items[place].price, 7777);
    let mut from = start(&source, Some(json!({"page": "item", "id": item.index})));
    more(&mut from, "编辑与迁移 > 完整复制");
    from.wait_for("text:/已完整复制/").unwrap();
    drop(from);

    let original = copy.files();
    let (mut app, _) = open(&copy.root);
    paste(&mut app);
    app.press("id:dialog >> text:连同物品定义").unwrap();
    app.press("id:dialog >> text:替换同名内容").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:物品 · 修改").unwrap();
    confirm(&mut app);
    let c = copy.open();
    assert_eq!(c.roster.items.len(), b.roster.items.len());
    let replaced = &c.roster.items[place];
    assert_eq!((&replaced.id, replaced.price), (&item.id, item.price));
    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

fn app_copy(app: &mut Headless) {
    app.press("text:/^完整复制 \\d+ 件装备的资源$/").unwrap();
    app.wait_for("text:/已完整复制/").unwrap();
}

/// 做成内容包，再从菜单或拖进窗口安装，结果与直接合并相同。
pub(super) fn a_pack_is_made_and_installed(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let (a, b) = (Catalog::open(&source, None).unwrap(), copy.open());
    let item = portable(&a, &b, &source);
    let folder = tempfile::tempdir().unwrap();
    let out = folder.path().join("kit");
    let mut from = start(&source, Some(json!({"page": "item", "id": item.index})));
    more(&mut from, "编辑与迁移 > 做成内容包…");
    from.clear("id:dialog >> label:名称").unwrap();
    from.type_text("id:dialog >> label:名称", "kit").unwrap();
    from.type_text("id:dialog >> label:许可证", "GPL-3.0")
        .unwrap();
    from.on_save_dialog(Some(out.clone())).unwrap();
    from.press("text:选择位置并生成…").unwrap();
    from.wait_for("text:/已生成内容包/").unwrap();
    drop(from);
    let info = fs::read(out.join("pack.json")).unwrap();
    let info: Value = serde_json::from_slice(&info).unwrap();
    assert_eq!(
        (&info["name"], &info["license"], &info["items"]),
        (&json!("kit"), &json!("GPL-3.0"), &json!([item.id]))
    );

    let original = copy.files();
    let (mut app, pictures) = open(&copy.root);
    app.on_open_dialog(vec![out.clone()]).unwrap();
    more(&mut app, "编辑与迁移 > 安装内容包…");
    app.wait_for("id:dialog >> text:/kit.*GPL-3.0/").unwrap();
    pictures.take(&mut app, "pack-install");
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    let c = copy.open();
    let added = c.roster.items.last().unwrap();
    assert_eq!((added.price, added.weight), (item.price, item.weight));
    assert!(added.models.iter().all(|m| !m.parts.is_empty()));
    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");

    let uri = format!("file:///{}", out.display()).replace('\\', "/");
    app.drop_files("id:browser", vec![uri]).unwrap();
    app.wait_for("id:dialog >> text:/kit.*GPL-3.0/").unwrap();
    app.press("text:关闭").unwrap();
    // 普通文件夹说明原因
    app.on_open_dialog(vec![folder.path().to_owned()]).unwrap();
    more(&mut app, "编辑与迁移 > 安装内容包…");
    app.wait_for("text:/没有 pack.json/").unwrap();
}

/// 粘贴、核对和制作内容包都没有漏译，解析库的提示也用英文。
pub(super) fn the_merge_screens_are_in_english(corpus: &Path) {
    let Some(source) = neighbour(corpus) else {
        return;
    };
    let copy = Copy::new(corpus);
    let (a, b) = (Catalog::open(&source, None).unwrap(), copy.open());
    let troop = namesake(&a, &b, &source);
    let english = |module: &Path, view: Option<Value>| {
        let start = Start {
            module: Some(module.to_owned()),
            view,
            ..Start::default()
        };
        Pictures::open(window(start, "en-US"))
    };
    // 名称来自 MOD 自己的中文表，只查对话框里的说明
    let check = |app: &Headless, own: &[String]| {
        let texts = app.screen().match_texts("id:dialog >> text:/./").unwrap();
        let left: Vec<_> = texts
            .into_iter()
            .filter(|t| chinese(&t.as_str()) && !own.iter().any(|n| t.contains(n.as_str())))
            .collect();
        assert!(left.is_empty(), "英文界面还有中文 {left:?}");
    };
    let mut own = vec![troop.name.clone()];
    let worn = troop.inventory.iter();
    own.extend(worn.map(|&i| a.roster.items[i].name.clone()));

    let view = json!({"page": "troop", "id": troop.index});
    let (mut from, pictures) = english(&source, Some(view));
    from.press("label:More").unwrap();
    from.choose_menu_item("Edit and transfer > Make content pack…")
        .unwrap();
    from.wait_for("id:dialog >> label:License").unwrap();
    check(&from, &own);
    pictures.take(&mut from, "english-pack");
    from.press("text:Close").unwrap();
    from.press("label:More").unwrap();
    from.choose_menu_item("Edit and transfer > Choose gear to copy…")
        .unwrap();
    from.press("text:/^Copy the assets of \\d+ items?$/")
        .unwrap();
    from.wait_for_gone("id:dialog", std::time::Duration::from_secs(10))
        .unwrap();
    drop(from);

    let (mut app, pictures) = english(&copy.root, None);
    app.press_key("mod+v").unwrap();
    app.press("id:dialog >> text:Items and troops").unwrap();
    check(&app, &own);
    pictures.take(&mut app, "english-merge");
    app.press("text:Preview changes").unwrap();
    app.wait_for("id:review >> text:Troop · add").unwrap();
    check(&app, &own);
    pictures.take(&mut app, "english-merge-review");
}

/// 副本内容完整，窗口改为使用副本，原来的 MOD 不变。
pub(super) fn a_module_is_copied_and_opened(corpus: &Path) {
    let copy = Copy::new(corpus);
    let original = copy.files();
    let out = copy.root.with_file_name("gekokujo_copy");
    let mut app = start(&copy.root, None);
    app.on_save_dialog(Some(out.clone())).unwrap();
    more(&mut app, "编辑与迁移 > 复制这个 MOD…");
    app.wait_for("text:/已复制到/").unwrap();
    app.wait_for("text:gekokujo_copy").unwrap();
    assert!(copy.files() == original);
    let inner = |root: &Path| -> Vec<_> {
        let relative = |(p, bytes): (PathBuf, Vec<u8>)| {
            let p = p.strip_prefix(root).unwrap().to_owned();
            (p, bytes)
        };
        contents(root).into_iter().map(relative).collect()
    };
    assert!(inner(&out) == inner(&copy.root), "副本与原来的 MOD 相同");
}
