/*
 * [INPUT]: 窗口测试入口、真实 MOD 及可选的战团本体
 * [OUTPUT]: 默认预览、标签跳转、试穿与 Agent 交接、网格详情和动作栏测试
 * [POS]: 只读桌面浏览回归，由 tests/window.rs 调用
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{Catalog, Headless, Path, json, mesh, required, row, search, start};

pub(super) fn starts_where_the_command_line_points(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    // 末尾是不存在的编号，应当忽略
    let ids = json!([
        mesh(&c, "birch_old_1"),
        mesh(&c, "birch_old_1.1"),
        c.meshes.len() + 100
    ]);
    let mut app = start(corpus, Some(json!({"page": "mesh", "ids": ids})));
    app.wait_for("text:2 个分件").unwrap();
    assert!(!app.screen().matches("id:inspector").unwrap());
    assert!(!app.shows("资源检查"));
    app.press("label:白模").unwrap();
    app.press("label:视角与网格").unwrap();
    app.choose_menu_item("地面网格").unwrap();
    app.press("label:重新取景 (F)").unwrap();
    app.press("label:专注预览").unwrap();
    assert!(!app.screen().matches("id:browser").unwrap());
    app.press_key("escape").unwrap();
    app.wait_for("id:browser").unwrap();
    app.wait_for("text:2 个分件").unwrap();
    app.press("label:详情").unwrap();
    app.wait_for("id:inspector >> text:bark_birch").unwrap();
    assert!(!app.shows("尺寸"));
    app.press("label:整体范围 · XYZ").unwrap();
    app.wait_for("id:inspector >> text:尺寸").unwrap();
    app.press("label:整体范围 · XYZ").unwrap();
    assert!(!app.shows("尺寸"));
    app.press_key("v").unwrap();
    assert!(!app.screen().matches("id:inspector").unwrap());
    app.press_key("v").unwrap();
    app.wait_for("id:inspector >> text:bark_birch").unwrap();
    app.press_key("i").unwrap();
    assert!(!app.screen().matches("id:inspector").unwrap());
    app.press_key("i").unwrap();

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

pub(super) fn selection_follows_the_modifier_keys(corpus: &Path) {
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

    app.press("label:详情").unwrap();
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

pub(super) fn levels_switch_only_matching_parts(corpus: &Path) {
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
        app.press("label:详情").unwrap();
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

pub(super) fn filters_match_the_tables(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let mut app = start(corpus, None);
    let heroes = c.roster.troops.iter().filter(|t| t.flags & 0x10 != 0);
    let heroes = heroes.count();
    assert!(heroes > 0);
    app.press("text:兵种 >> nth=0").unwrap();
    app.press("label:筛选").unwrap();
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

pub(super) fn actor_controls_are_optional(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let troop = c.roster.troops.iter().find(|t| t.level > 0).unwrap();
    let mut app = start(corpus, Some(json!({"page": "troop", "id": troop.index})));
    // 语料没有自带本体骨架。缺少本体时保留检查入口，不显示无法操作的时间轴。
    if !c.summary.game_found {
        app.wait_for("text:/没有可绘制的网格/").unwrap();
        assert!(!app.shows("动作"));
        app.press("label:详情").unwrap();
        app.wait_for("id:inspector").unwrap();
        return;
    }
    app.wait_for("text:动作").unwrap();
    assert!(!app.screen().matches("label:播放或暂停动作").unwrap());
    app.press("text:动作").unwrap();
    app.wait_for("label:播放或暂停动作").unwrap();
    app.press("text:动作").unwrap();
    assert!(!app.screen().matches("label:播放或暂停动作").unwrap());
}

pub(super) fn equipment_starts_on_its_own(corpus: &Path) {
    let c = Catalog::open(corpus, None).unwrap();
    let item = c
        .roster
        .items
        .iter()
        .find(|i| i.slot == "body" && !c.roster.wearers(i.index).is_empty())
        .unwrap();
    let wearer = &c.roster.troops[c.roster.wearers(item.index)[0]];
    let mut app = start(corpus, Some(json!({"page": "item", "id": item.index})));
    app.press("label:详情").unwrap();
    app.wait_for("text:无试穿").unwrap();
    assert!(!app.shows("穿戴清单"));
    app.press("text:复制给 Agent").unwrap();
    let command = format!("item {} --wearer none", item.index);
    assert!(app.screen().clipboard().unwrap().contains(&command));

    app.press("label:试穿").unwrap();
    app.press("role:option >> text:基础体型").unwrap();
    app.wait_for("label:穿戴清单").unwrap();
    app.press("label:穿戴清单").unwrap();
    app.wait_for("label:头部").unwrap();
    app.press("label:穿戴清单").unwrap();
    app.press("text:复制给 Agent").unwrap();
    let command = format!("item {} --wearer base", item.index);
    assert!(app.screen().clipboard().unwrap().contains(&command));

    app.press("label:试穿").unwrap();
    app.press("role:option >> text:无试穿").unwrap();
    assert!(!app.shows("穿戴清单"));
    app.press(&format!("id:inspector >> text:{} >> nth=0", wearer.name))
        .unwrap();
    app.wait_for(&format!("id:inspector >> text:{}", wearer.id))
        .unwrap();
    app.wait_for("label:头部").unwrap();
}
