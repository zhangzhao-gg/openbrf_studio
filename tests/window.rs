/*
 * [INPUT]: scripts/corpus.sh 下载的 gekokujo，以及它的可写副本
 * [OUTPUT]: 在无界面引擎中操作主窗口的断言，写入结果由重新打开的资源库和命令行核对
 * [POS]: 窗口的端到端测试，不检查 GPU 画面
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use nsh_core::{
    geometry::size,
    platform::{Idiom, Os},
    prelude::px,
};
use nsh_engine::EngineConfig;
use nsh_testing::Headless;
use openbrf_studio::{
    Catalog,
    window::{Start, root},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

/// 真实 MOD 的一份可写副本，测试结束后删除。
struct Copy {
    _folder: tempfile::TempDir,
    root: PathBuf,
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap().map(Result::unwrap) {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            if entry.file_name() != ".git" {
                copy_folder(&entry.path(), &target);
            }
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

impl Copy {
    fn new(corpus: &Path) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("gekokujo");
        copy_folder(corpus, &root);
        Self {
            root: root.canonicalize().unwrap(),
            _folder: folder,
        }
    }

    fn open(&self) -> Catalog {
        Catalog::open(&self.root, None).unwrap()
    }

    /// 除操作历史外全部文件的内容。
    fn files(&self) -> BTreeMap<PathBuf, Vec<u8>> {
        fn read(folder: &Path, all: &mut BTreeMap<PathBuf, Vec<u8>>) {
            for entry in fs::read_dir(folder).unwrap().map(Result::unwrap) {
                if entry.file_name() == ".openbrf-studio" {
                    continue;
                }
                if entry.file_type().unwrap().is_dir() {
                    read(&entry.path(), all);
                } else {
                    all.insert(entry.path(), fs::read(entry.path()).unwrap());
                }
            }
        }
        let mut all = BTreeMap::new();
        read(&self.root, &mut all);
        all
    }
}

fn required() -> String {
    std::env::var("OPENBRF_CORPUS_REQUIRED").unwrap_or_default()
}

fn start(module: &Path, view: Option<Value>) -> Headless {
    let mut config = EngineConfig::new(root(Start {
        module: Some(module.to_owned()),
        game: None,
        view,
        update: None,
    }));
    config.viewport = size(px(1280.), px(820.));
    config.environment.idiom = Idiom::Desktop;
    config.environment.os = if cfg!(windows) {
        Os::Windows
    } else if cfg!(target_os = "macos") {
        Os::MacOs
    } else {
        Os::Linux
    };
    let mut app = Headless::start(config).unwrap();
    app.wait_for("id:browser").unwrap();
    app
}

/// 在左栏搜索并等到首条结果出现在属性栏。
fn search(app: &mut Headless, name: &str) {
    app.clear("label:搜索").unwrap();
    app.type_text("label:搜索", name).unwrap();
    app.wait_for(&row(name)).unwrap();
}

fn row(name: &str) -> String {
    format!("label:资源列表 >> text:{name}")
}

/// 右键一行并选择菜单项。
fn choose(app: &mut Headless, name: &str, command: &str) {
    app.right_click(&row(name)).unwrap();
    app.choose_menu_item(command).unwrap();
}

fn into_new_package(app: &mut Headless, name: &str) {
    app.press("label:目标资源包").unwrap();
    app.press("role:option >> text:＋ 新建 BRF").unwrap();
    app.clear("label:新包名").unwrap();
    app.type_text("label:新包名", name).unwrap();
}

/// 先核对变更预览再确认，等到重新扫描完成。
fn confirm(app: &mut Headless) {
    app.wait_for("id:review").unwrap();
    app.press("text:确认并保存").unwrap();
    app.wait_for_gone("id:dialog", Duration::from_secs(10))
        .unwrap();
    app.wait_for("text:/已保存 \\d+ 个文件/").unwrap();
}

fn mesh(c: &Catalog, name: &str) -> usize {
    let found = c.meshes.iter().position(|m| m.record.name == name);
    found.unwrap_or_else(|| panic!("没有网格 {name}"))
}

fn has_mesh(c: &Catalog, archive: &str, name: &str) -> bool {
    c.meshes
        .iter()
        .any(|m| m.record.name == name && c.summary.archives[m.source].file == archive)
}

/// 位于可写资源包、材质与贴图都能解析、名称在包内唯一的网格。
fn editable_mesh(c: &Catalog) -> usize {
    let unique = |id: usize| {
        let m = &c.meshes[id];
        let same = c
            .meshes
            .iter()
            .filter(|o| o.source == m.source && o.record.name.eq_ignore_ascii_case(&m.record.name));
        same.count() == 1
    };
    let found = (0..c.meshes.len()).find(|&id| {
        let m = &c.meshes[id];
        let trace = c.trace(id).unwrap();
        c.summary.archives[m.source].editable
            && m.record.triangles > 100
            && !m.record.name.contains('.')
            && unique(id)
            && trace.materials.first().is_some_and(|d| {
                d.source.editable
                    && d.maps
                        .iter()
                        .any(|m| m.slot == "diffuse" && m.file.is_some())
            })
    });
    found.expect("语料中有可编辑的网格")
}

fn starts_where_the_command_line_points(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    // 末尾是不存在的编号，应当忽略
    let ids = json!([
        mesh(&c, "birch_old_1"),
        mesh(&c, "birch_old_1.1"),
        c.meshes.len() + 100
    ]);
    let mut app = start(corpus, Some(json!({"page": "mesh", "ids": ids})));
    app.wait_for("text:已选分件").unwrap();
    app.wait_for("id:inspector >> text:bark_birch").unwrap();

    // 从网格逐级追踪到材质和贴图
    search(&mut app, "maple_red_2");
    app.press(&row("maple_red_2")).unwrap();
    app.press("id:inspector >> text:bark_maple >> nth=0")
        .unwrap();
    app.wait_for("text:标志位").unwrap();
    app.press("label:打开贴图与引用 >> nth=0").unwrap();
    app.wait_for("text:实际文件").unwrap();
    assert!(app.shows("bark_maple.dds"));
}

fn selection_follows_the_modifier_keys(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let families = c.mesh_families();
    let level = families
        .iter()
        .flat_map(|f| &f.levels)
        .find(|l| l.lod.is_none() && (3..8).contains(&l.parts.len()))
        .expect("语料中有多个分件的模型");
    let name = |i: usize| c.meshes[level.parts[i].1].record.name.clone();
    let count = level.parts.len();
    let mut app = start(
        corpus,
        Some(json!({"page": "mesh", "ids": [level.parts[0].1]})),
    );
    let family = families
        .iter()
        .find(|f| f.levels.iter().any(|l| std::ptr::eq(l, level)))
        .unwrap();
    app.clear("label:搜索").unwrap();
    app.type_text("label:搜索", &family.name).unwrap();
    app.wait_for(&row(&name(2))).unwrap();

    let chosen = |app: &Headless| {
        let texts = app.screen().texts();
        let at = texts.iter().position(|t| *t == "已选分件");
        at.map_or(1, |i| texts[i + 1].parse::<usize>().unwrap())
    };
    app.press(&row(&name(0))).unwrap();
    app.hold_keys("shift", true).unwrap();
    app.press(&row(&name(2))).unwrap();
    assert_eq!(chosen(&app), 3, "按住 Shift 选中两行之间的全部分件");
    // 反向缩短时起点不动
    app.press(&row(&name(1))).unwrap();
    assert_eq!(chosen(&app), 2);
    app.hold_keys("shift", false).unwrap();
    app.hold_keys("mod", true).unwrap();
    app.press(&row(&name(2))).unwrap();
    assert_eq!(chosen(&app), 3, "按住 ⌘ 或 Ctrl 增加一件");
    app.press(&row(&name(2))).unwrap();
    assert_eq!(chosen(&app), 2, "再次点击取消这一件");
    app.hold_keys("mod", false).unwrap();
    app.press(&row(&name(1))).unwrap();
    assert_eq!(chosen(&app), 1, "松开后单击只保留一件");

    app.press_key("g").unwrap();
    assert_eq!(chosen(&app), count, "G 选中整组");
    app.press_key("escape").unwrap();
    assert_eq!(chosen(&app), 1, "Esc 回到单件");
}

fn levels_switch_only_matching_parts(corpus: &Path) {
    let module = corpus.with_file_name("undead-calradia");
    if !module.join("module.ini").is_file() {
        assert!(
            !required().contains("undead-calradia"),
            "缺少语料，先运行 scripts/corpus.sh undead-calradia"
        );
        return println!("跳过，运行 scripts/corpus.sh undead-calradia 后再测");
    }
    // skeleton_head 的原模有主体和 .1 两件，各级 LOD 只有主体
    let c = Catalog::open(&module, None).unwrap();
    let [whole, extra, low] =
        ["skeleton_head", "skeleton_head.1", "skeleton_head.lod1"].map(|name| mesh(&c, name));
    let faces = |id: usize| c.meshes[id].record.triangles.to_string();
    let open = |ids: &[usize]| {
        let mut app = start(&module, Some(json!({"page": "mesh", "ids": ids})));
        app.wait_for("label:模型精度").unwrap();
        app.press("label:模型精度").unwrap();
        app.wait_for("text:/^LOD 1/").unwrap();
        app
    };

    let mut app = open(&[whole, extra]);
    app.press("text:LOD 1 · 1 件").unwrap();
    app.wait_for(&format!("id:inspector >> text:{}", faces(low)))
        .unwrap();
    assert!(
        app.shows("skeleton_head.lod1"),
        "整组跟随目标层级的实际分件"
    );

    // 只选 .1 时没有可对应的低模，不能切换
    let mut app = open(&[extra]);
    app.wait_for("text:LOD 1 · 缺少对应分件").unwrap();
    let _ = app.press("text:LOD 1 · 缺少对应分件");
    app.press_key("escape").unwrap();
    app.wait_for(&format!("id:inspector >> text:{}", faces(extra)))
        .unwrap();
}

fn filters_match_the_tables(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let mut app = start(corpus, None);
    let heroes = c.roster.troops.iter().filter(|t| t.flags & 0x10 != 0);
    let heroes = heroes.count();
    assert!(heroes > 0);
    app.press("text:兵种 >> nth=0").unwrap();
    app.press("id:browser >> text:英雄").unwrap();
    app.wait_for(&format!("id:browser >> text:{heroes}"))
        .unwrap();

    // 阵营筛选
    app.press("id:browser >> text:全部").unwrap();
    let faction = c
        .roster
        .factions
        .iter()
        .find(|f| {
            c.roster
                .troops
                .iter()
                .filter(|t| t.faction == f.index)
                .count()
                > 3
        })
        .unwrap();
    let members = c
        .roster
        .troops
        .iter()
        .filter(|t| t.faction == faction.index);
    let members = members.count();
    app.press("label:资源包、类型或阵营").unwrap();
    let option = format!("role:option >> text:{}", faction.name);
    app.wait_for(&option).unwrap();
    app.press(&option).unwrap();
    app.wait_for(&format!("id:browser >> text:{members}"))
        .unwrap();

    // 必带装备标出，装备页按大类筛选
    app.press("text:装备").unwrap();
    app.press("id:browser >> text:防具").unwrap();
    let armor = c
        .roster
        .items
        .iter()
        .filter(|i| (12..=15).contains(&i.kind));
    let armor = armor.count();
    app.wait_for(&format!("id:browser >> text:{armor}"))
        .unwrap();
}

fn a_transform_is_previewed_written_and_reverted(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    let id = editable_mesh(&c);
    let (name, file) = (
        c.meshes[id].record.name.clone(),
        c.summary.archives[c.meshes[id].source].file.clone(),
    );
    let before = c.geometry(id).unwrap().positions;
    let original = copy.files();
    let mut app = start(&copy.root, Some(json!({"page": "mesh", "ids": [id]})));
    app.wait_for("text:编辑资源").unwrap();
    app.press("text:编辑资源").unwrap();
    app.press("label:修改类型").unwrap();
    app.press("text:缩放与位置").unwrap();
    app.clear("label:缩放").unwrap();
    app.type_text("label:缩放", "2").unwrap();
    app.clear("label:Z 位移").unwrap();
    app.type_text("label:Z 位移", "0.5").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:difference").unwrap();
    assert!(copy.files() == original, "预览不能改动文件");

    // 核对之后又改了数值，旧计划作废
    app.clear("label:缩放").unwrap();
    app.type_text("label:缩放", "3").unwrap();
    assert!(!app.shows("写入并备份"));
    app.press("text:预览变更").unwrap();
    app.wait_for("text:写入并备份").unwrap();
    app.press("text:写入并备份").unwrap();
    app.wait_for(&format!("text:/已保存 {}/", file.replace('.', "\\.")))
        .unwrap();
    let after = copy.open();
    let moved = after.geometry(mesh(&after, &name)).unwrap().positions;
    let placed = before.chunks(3).zip(moved.chunks(3)).all(|(a, b)| {
        (a[0] * 3. - b[0]).abs() < 1e-3
            && (a[1] * 3. - b[1]).abs() < 1e-3
            && (a[2] * 3. + 0.5 - b[2]).abs() < 1e-3
    });
    assert!(placed, "写入的坐标等于缩放三倍再上移半米");
    let changed: Vec<_> = copy
        .files()
        .into_iter()
        .filter(|(path, bytes)| original.get(path) != Some(bytes))
        .map(|(path, _)| path)
        .collect();
    assert_eq!(changed, [copy.root.join("Resource").join(&file)]);

    app.wait_for("text:编辑资源").unwrap();
    app.press("text:编辑资源").unwrap();
    app.press("label:修改类型").unwrap();
    app.press("text:回退上次修改").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("text:确认回退").unwrap();
    app.press("text:确认回退").unwrap();
    app.wait_for("text:编辑资源").unwrap();
    assert!(copy.files() == original, "回退后与原文件逐字节相同");
}

fn a_material_is_replaced_from_suggestions(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    let id = editable_mesh(&c);
    let old = c.meshes[id].record.material.clone();
    let name = c.meshes[id].record.name.clone();
    let next = c
        .materials()
        .map(|m| m.record.name.clone())
        .find(|n| {
            let same = c.materials().filter(|m| m.record.name.contains(n.as_str()));
            *n != old && n.len() > 8 && same.count() == 1 && !old.contains(n.as_str())
        })
        .unwrap();
    let mut app = start(&copy.root, Some(json!({"page": "mesh", "ids": [id]})));
    app.wait_for("text:编辑资源").unwrap();
    app.press("text:编辑资源").unwrap();
    app.type_text("label:新名称", &next[..next.len() - 2])
        .unwrap();
    app.wait_for(&format!("id:editor >> text:{next}")).unwrap();
    app.press(&format!("id:editor >> text:{next}")).unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("text:写入并备份").unwrap();
    app.press("text:写入并备份").unwrap();
    app.wait_for("text:/已保存 .*原件备份/").unwrap();
    let after = copy.open();
    assert_eq!(after.meshes[mesh(&after, &name)].record.material, next);
}

fn a_model_moves_to_another_module_and_back(corpus: &Path) {
    let (source, target) = (Copy::new(corpus), Copy::new(corpus));
    let c = source.open();
    let id = editable_mesh(&c);
    let name = c.meshes[id].record.name.clone();
    // 目标 MOD 去掉这个资源包，粘贴时必须带上材质和贴图
    let archive = c.summary.archives[c.meshes[id].source].file.clone();
    let stem = archive.trim_end_matches(".brf");
    let ini = fs::read_to_string(target.root.join("module.ini")).unwrap();
    let kept: Vec<_> = ini.lines().filter(|l| !l.contains(stem)).collect();
    fs::write(target.root.join("module.ini"), kept.join("\r\n")).unwrap();
    fs::remove_file(target.root.join("Resource").join(&archive)).unwrap();
    let original = target.files();

    let mut from = start(&source.root, Some(json!({"page": "mesh", "ids": [id]})));
    from.wait_for(&row(&name)).unwrap();
    choose(&mut from, &name, "完整复制");
    from.wait_for("text:/已完整复制/").unwrap();
    drop(from);

    let mut app = start(&target.root, None);
    app.press_key("mod+v").unwrap();
    app.wait_for("text:完整粘贴到资源包").unwrap();
    app.clear("label:新包名").unwrap();
    app.type_text("label:新包名", "from_neighbour.brf").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review").unwrap();
    assert!(target.files() == original, "预览不能改动文件");
    app.press("text:返回修改").unwrap();
    app.wait_for("text:from_neighbour.brf").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    // 重新扫描后定位到新增的模型
    app.wait_for(&format!("id:inspector >> text:{name}"))
        .unwrap();
    let after = target.open();
    assert!(has_mesh(&after, "from_neighbour.brf", &name));
    let trace = after.trace(mesh(&after, &name)).unwrap();
    assert!(trace.materials[0].maps.iter().any(|m| m.file.is_some()));

    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("撤销资源操作…").unwrap();
    confirm(&mut app);
    assert!(target.files() == original, "撤销后与原文件逐字节相同");
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("重做资源操作…").unwrap();
    confirm(&mut app);
    assert!(has_mesh(&target.open(), "from_neighbour.brf", &name));
}

fn motions_move_between_modules(corpus: &Path) {
    let source = corpus.with_file_name("undead-calradia");
    if !source.join("module.ini").is_file() {
        return println!("跳过，运行 scripts/corpus.sh undead-calradia 后再测");
    }
    let from = Catalog::open(&source, None).unwrap();
    let troop = from.roster.troops.iter().find(|t| t.level > 0).unwrap();
    let mut app = start(&source, Some(json!({"page": "troop", "id": troop.index})));
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("选择要复制的动作…").unwrap();
    app.type_text("label:搜索动作", "crouch_unarmed").unwrap();
    app.press("label:动作列表 >> text:crouch_unarmed").unwrap();
    app.press("text:复制 1 个动作").unwrap();
    app.wait_for("text:/已复制动作和动画/").unwrap();
    drop(app);

    let target = Copy::new(corpus);
    let original = target.files();
    let mut app = start(&target.root, None);
    app.press_key("mod+v").unwrap();
    app.wait_for("text:粘贴动作").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:/顺序号/").unwrap();
    confirm(&mut app);
    let after = target.open();
    let find = |c: &Catalog| {
        let action = c.roster.actions.iter().find(|a| a.name == "crouch_unarmed");
        c.clip(action.unwrap().variants[0].clip.expect("动画已迁移"))
            .unwrap()
    };
    assert_eq!(find(&after).rotations, find(&from).rotations);
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("撤销资源操作…").unwrap();
    confirm(&mut app);
    assert!(target.files() == original, "撤销后与原文件逐字节相同");
}

/// 选中的两个分件材质不同，导出再导入后仍是两个分件，各自沿用原材质。
fn models_round_trip_as_smd(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    let parts = ["birch_old_1", "birch_old_1.1"].map(|name| mesh(&c, name));
    let outside = tempfile::tempdir().unwrap();
    let file = outside.path().join("edited_birch.smd");
    let mut app = start(&copy.root, Some(json!({"page": "mesh", "ids": parts})));
    app.wait_for("text:已选分件").unwrap();
    app.on_save_dialog(Some(file.clone())).unwrap();
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("导出 SMD…").unwrap();
    app.wait_for("text:/已导出/").unwrap();

    app.on_open_dialog(vec![file]).unwrap();
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("导入 SMD…").unwrap();
    app.wait_for("id:dialog >> label:骨架").unwrap();
    into_new_package(&mut app, "from_blender.brf");
    app.press("text:预览变更").unwrap();
    confirm(&mut app);

    let after = copy.open();
    let names = ["edited_birch.1", "edited_birch.2"];
    for (part, name) in parts.into_iter().zip(names) {
        assert!(has_mesh(&after, "from_blender.brf", name));
        let (old, new) = (
            &c.meshes[part].record,
            &after.meshes[mesh(&after, name)].record,
        );
        assert_eq!(new.material, old.material);
        assert_eq!(new.triangles, old.triangles);
    }
}

fn a_copy_is_refused_after_its_source_changes(corpus: &Path) {
    let (source, target) = (Copy::new(corpus), Copy::new(corpus));
    let c = source.open();
    let id = editable_mesh(&c);
    let name = c.meshes[id].record.name.clone();
    let mut from = start(&source.root, Some(json!({"page": "mesh", "ids": [id]})));
    from.wait_for(&row(&name)).unwrap();
    choose(&mut from, &name, "完整复制");
    from.wait_for("text:/已完整复制/").unwrap();
    choose(&mut from, &name, "重命名…");
    from.clear("id:dialog >> label:名称").unwrap();
    from.type_text("id:dialog >> label:名称", "studio_moved_on")
        .unwrap();
    from.press("text:预览变更").unwrap();
    confirm(&mut from);

    let original = target.files();
    let mut app = start(&target.root, None);
    app.press_key("mod+v").unwrap();
    app.wait_for("text:完整粘贴到资源包").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("text:/复制后来源已变化/").unwrap();
    assert!(!app.shows("确认并保存"));
    assert!(target.files() == original, "拒绝后不能改动文件");
}

fn records_are_renamed_duplicated_and_deleted(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    let id = editable_mesh(&c);
    let name = c.meshes[id].record.name.clone();
    let mut app = start(&copy.root, Some(json!({"page": "mesh", "ids": [id]})));
    app.wait_for(&row(&name)).unwrap();

    choose(&mut app, &name, "创建副本…");
    into_new_package(&mut app, "spare.brf");
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    let after = copy.open();
    let spare = after
        .meshes
        .iter()
        .find(|m| after.summary.archives[m.source].file == "spare.brf")
        .expect("副本写入新包")
        .record
        .name
        .clone();
    app.wait_for(&row(&spare)).unwrap();

    choose(&mut app, &spare, "重命名…");
    app.clear("id:dialog >> label:名称").unwrap();
    app.type_text("id:dialog >> label:名称", "studio_renamed")
        .unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    assert!(has_mesh(&copy.open(), "spare.brf", "studio_renamed"));

    app.wait_for(&row("studio_renamed")).unwrap();
    choose(&mut app, "studio_renamed", "删除记录…");
    confirm(&mut app);
    assert!(!has_mesh(&copy.open(), "spare.brf", "studio_renamed"));
}

fn files_are_imported_and_materials_created(corpus: &Path) {
    let copy = Copy::new(corpus);
    let mut app = start(&copy.root, None);

    // 导入一张真实 DDS
    let picture = fs::read_dir(corpus.join("Textures")).unwrap();
    let picture = picture
        .map(|f| f.unwrap().path())
        .find(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("dds")))
        .unwrap();
    let outside = tempfile::tempdir().unwrap();
    let dds = outside.path().join("studio_imported.dds");
    fs::copy(&picture, &dds).unwrap();
    app.on_open_dialog(vec![dds.clone()]).unwrap();
    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("导入 DDS…").unwrap();
    app.wait_for("text:导入 DDS").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    let written = copy.root.join("Textures/studio_imported.dds");
    assert_eq!(fs::read(written).unwrap(), fs::read(&dds).unwrap());

    app.press("text:编辑 ▾").unwrap();
    app.choose_menu_item("新建材质…").unwrap();
    app.type_text("id:dialog >> label:名称", "studio_steel")
        .unwrap();
    app.clear("id:dialog >> label:底色 A").unwrap();
    app.type_text("id:dialog >> label:底色 A", "studio_imported")
        .unwrap();
    app.clear("id:dialog >> label:光泽度 / RGB").unwrap();
    app.type_text("id:dialog >> label:光泽度 / RGB", "20 0.5 0.5 0.5")
        .unwrap();
    into_new_package(&mut app, "steel.brf");
    // 填错时说明原因，不生成计划
    app.clear("id:dialog >> label:标志位").unwrap();
    app.type_text("id:dialog >> label:标志位", "bright")
        .unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("text:标志位需要十六进制或十进制整数").unwrap();
    app.clear("id:dialog >> label:标志位").unwrap();
    app.type_text("id:dialog >> label:标志位", "0x100").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    let after = copy.open();
    let made = after
        .materials()
        .find(|m| m.record.name == "studio_steel")
        .expect("材质已写入");
    assert_eq!(made.record.flags, 0x100);
    assert_eq!(made.record.specular, [20., 0.5, 0.5, 0.5]);
    assert_eq!(made.record.maps[0], "studio_imported");
}

fn a_troop_hands_over_chosen_equipment(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let troop = c
        .roster
        .troops
        .iter()
        .find(|t| {
            let armed = |i: &usize| c.roster.items.get(*i).is_some_and(|i| i.slot == "body");
            t.level > 0 && t.inventory.len() > 4 && t.inventory.iter().any(armed)
        })
        .unwrap();
    let view = json!({"page": "troop", "id": troop.index});
    let mut app = start(corpus, Some(view));
    app.wait_for("text:选择要复制的装备…").unwrap();
    app.press("text:选择要复制的装备…").unwrap();
    app.press("text:清空").unwrap();
    let body = troop
        .inventory
        .iter()
        .map(|&i| &c.roster.items[i])
        .find(|i| i.slot == "body")
        .unwrap();
    app.press(&format!(
        "id:dialog >> role:checkbox[{}] >> nth=0",
        body.name
    ))
    .unwrap();
    app.press("text:完整复制 1 件装备的资源").unwrap();
    app.wait_for("text:/已完整复制/").unwrap();
    let board = std::env::var_os("OPENBRF_STUDIO_CLIPBOARD").unwrap();
    let request: Value = serde_json::from_slice(&fs::read(board).unwrap()).unwrap();
    assert_eq!(request["pick"]["troop"], troop.index);
    assert_eq!(request["pick"]["items"], json!([body.index]));
}

fn the_brief_runs_on_the_command_line(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let ids = [mesh(&c, "birch_old_1"), mesh(&c, "maple_red_2")];
    let mut app = start(corpus, Some(json!({"page": "mesh", "ids": ids})));
    app.wait_for("text:已选分件").unwrap();
    // 两件属于不同模型，列表不筛选，滚动到当前一件
    app.wait_for(&row("birch_old_1")).unwrap();
    app.press("text:复制给 Agent").unwrap();
    app.wait_for("text:/已复制 2 个网格/").unwrap();
    let text = app.screen().clipboard().unwrap().to_owned();
    let command = text
        .rsplit("```")
        .nth(1)
        .unwrap()
        .split_once('\n')
        .unwrap()
        .1;
    let program = std::env::current_exe().unwrap();
    let command = command.replacen(
        program.to_str().unwrap(),
        env!("CARGO_BIN_EXE_openbrf-studio"),
        1,
    );
    let shell = if cfg!(windows) {
        ["powershell", "-NoProfile", "-Command"].to_vec()
    } else {
        ["sh", "-c"].to_vec()
    };
    let out = Command::new(shell[0])
        .args(&shell[1..])
        .arg(command.trim())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let found = String::from_utf8(out.stdout).unwrap();
    for name in ["birch_old_1", "maple_red_2"] {
        assert!(found.contains(name), "命令查到 {name}");
    }
}

fn checks_lead_to_the_record(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let report = openbrf_studio::resources::check(&c, true).unwrap();
    let missing = report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["type"] == "missing_mesh")
        .count();
    assert!(missing > 0);
    let mut app = start(corpus, None);
    app.press("text:资源检查").unwrap();
    app.wait_for("text:深度检查网格、贴图与动画").unwrap();
    app.press("text:深度检查网格、贴图与动画").unwrap();
    app.wait_for("text:/深度检查用时/").unwrap();
    app.press(&format!("text:/模型缺失 · {missing}$/")).unwrap();
    app.wait_for("text:/ → .*↗/").unwrap();
    app.press("text:/ → .*↗/ >> nth=0").unwrap();
    app.wait_for("id:inspector >> text:护甲 头/身/腿").unwrap();
    assert!(!app.shows("深度检查网格、贴图与动画"));
}

fn pictures_show_channels_and_export_at_full_size(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let id = c.images.iter().position(|i| i.file.is_some()).unwrap();
    let info = c.image_info(id, None).unwrap();
    let mut app = start(corpus, None);
    app.press("text:资源").unwrap();
    app.press("id:browser >> text:贴图").unwrap();
    app.press("id:browser >> text:全部").unwrap();
    search(&mut app, &c.images[id].name);
    app.press(&row(&c.images[id].name)).unwrap();
    let size = format!("text:/{} × {}/", info.width, info.height);
    app.wait_for(&size).unwrap();
    app.press("text:Alpha").unwrap();
    app.wait_for(&size).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let png = folder.path().join("picture.png");
    app.on_save_dialog(Some(png.clone())).unwrap();
    app.press("text:导出 PNG").unwrap();
    app.wait_for("text:/已导出/").unwrap();
    // PNG 头部的宽和高
    let bytes = fs::read(png).unwrap();
    let word = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    assert_eq!((word(16), word(20)), (info.width, info.height));
}

fn a_rescan_keeps_the_place_and_failures_are_explained(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    let id = mesh(&c, "maple_red_2");
    let mut app = start(&copy.root, Some(json!({"page": "mesh", "ids": [id]})));
    app.wait_for("id:inspector >> text:maple_red_2").unwrap();
    // 外部工具在前面插入资源包，编号整体后移
    let donor = c.summary.archives.iter().find(|a| a.editable).unwrap();
    fs::copy(
        copy.root.join("Resource").join(&donor.file),
        copy.root.join("Resource/aaa_first.brf"),
    )
    .unwrap();
    let ini = fs::read_to_string(copy.root.join("module.ini")).unwrap();
    let mut lines: Vec<_> = ini.lines().collect();
    let at = lines
        .iter()
        .position(|l| l.trim_start().starts_with("load_mod_resource"))
        .unwrap();
    lines.insert(at, "load_mod_resource = aaa_first");
    fs::write(copy.root.join("module.ini"), lines.join("\r\n")).unwrap();
    let moved = mesh(&copy.open(), "maple_red_2");
    assert_ne!(moved, id);
    app.press("text:重新扫描").unwrap();
    app.wait_for(&format!("id:inspector >> text:#{moved}"))
        .unwrap();
    assert!(app.shows("maple_red_2"));

    // 换成没有 module.ini 的目录时说明原因，当前内容不变
    let empty = tempfile::tempdir().unwrap();
    app.on_open_dialog(vec![empty.path().to_owned()]).unwrap();
    app.press("text:打开 MOD").unwrap();
    app.wait_for("text:读取失败").unwrap();
    app.press("text:关闭").unwrap();
    assert!(app.shows("maple_red_2"));
}

fn a_new_version_is_announced_inside_the_window(corpus: &Path) {
    // 官网 0.2.2 清单经签名校验后的内容
    let info = || {
        Ok(json!({
            "app": "openbrf-studio", "current": "0.2.1", "latest": "0.2.2",
            "platform": "macos-aarch64", "supported": true, "available": true,
            "requires_approval": true,
            "changes": ["修复同一 BRF 内重名分件被忽略、兵种预览缺少衣甲的问题。"],
        }))
    };
    let mut config = EngineConfig::new(root(Start {
        module: Some(corpus.to_owned()),
        update: Some(info),
        ..Start::default()
    }));
    config.viewport = size(px(1280.), px(820.));
    let mut app = Headless::start(config).unwrap();
    app.wait_for("text:OpenBRF Studio 有新版本").unwrap();
    app.wait_for("text:/0.2.1 → 0.2.2/").unwrap();
    app.press("text:关闭").unwrap();
    // 提示不影响打开 MOD
    app.wait_for("id:browser").unwrap();
}

type Test = fn(&Path);

fn main() {
    let corpus = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus/gekokujo");
    if !corpus.join("module.ini").is_file() {
        assert!(
            !required().contains("gekokujo"),
            "缺少语料，先运行 scripts/corpus.sh gekokujo"
        );
        println!("跳过，运行 scripts/corpus.sh gekokujo 后再测");
        return;
    }
    let corpus = corpus.canonicalize().unwrap();
    let board = tempfile::tempdir().unwrap();
    // SAFETY: 此时只有主线程
    unsafe {
        std::env::set_var(
            "OPENBRF_STUDIO_CLIPBOARD",
            board.path().join("clipboard.json"),
        );
    }
    let filter = std::env::args().skip(1).find(|a| !a.starts_with('-'));
    let tests: &[(&str, Test)] = &[
        ("start", starts_where_the_command_line_points),
        ("selection", selection_follows_the_modifier_keys),
        ("levels", levels_switch_only_matching_parts),
        ("filters", filters_match_the_tables),
        ("transform", a_transform_is_previewed_written_and_reverted),
        ("material", a_material_is_replaced_from_suggestions),
        ("move", a_model_moves_to_another_module_and_back),
        ("motions", motions_move_between_modules),
        ("stale", a_copy_is_refused_after_its_source_changes),
        ("records", records_are_renamed_duplicated_and_deleted),
        ("import", files_are_imported_and_materials_created),
        ("smd", models_round_trip_as_smd),
        ("kit", a_troop_hands_over_chosen_equipment),
        ("brief", the_brief_runs_on_the_command_line),
        ("checks", checks_lead_to_the_record),
        ("pictures", pictures_show_channels_and_export_at_full_size),
        ("update", a_new_version_is_announced_inside_the_window),
        (
            "rescan",
            a_rescan_keeps_the_place_and_failures_are_explained,
        ),
    ];
    for &(name, test) in tests {
        if filter.as_ref().is_none_or(|f| name.contains(f.as_str())) {
            let start = std::time::Instant::now();
            test(&corpus);
            println!("{name} 通过，{} 毫秒", start.elapsed().as_millis());
        }
    }
}
