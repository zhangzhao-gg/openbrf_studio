/*
 * [INPUT]: 窗口测试入口、真实 MOD 的副本和 .local/models 里的公开骨骼模型
 * [OUTPUT]: 模型导入与替换、骨骼位置、动作区间、事件和受击范围的端到端测试
 * [POS]: 骨骼动画编辑的窗口回归，由 tests/window.rs 调用
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    Catalog, Copy, Headless, Path, PathBuf, Start, Value, chinese, confirm, json, more,
    picture::Pictures, required, start, window,
};
use glam::Vec3;
use nsh_core::{
    EventKind, EventPayload, MouseEvent, PressEvent,
    keymap::Modifiers,
    prelude::{MouseButton, point, px},
};
use openbrf_studio::viewport::{Camera, Grip};
use std::fs;

/// 公开的骨骼模型，缺少时跳过。
fn rig(name: &str) -> Option<PathBuf> {
    let file = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join(".local/models")
        .join(name);
    if !file.is_file() {
        assert!(
            !required().contains("models"),
            "缺少模型，先运行 scripts/models.sh"
        );
        println!("跳过，缺少 .local/models/{name}");
        return None;
    }
    Some(file)
}

fn open(module: &Path, view: Option<Value>) -> (Headless, Pictures) {
    let start = Start {
        module: Some(module.to_owned()),
        view,
        ..Start::default()
    };
    Pictures::open(window(start, "zh-CN"))
}

/// 选择文件并等到检查完成。
fn choose(app: &mut Headless, file: &Path) {
    app.on_open_dialog(vec![file.to_owned()]).unwrap();
    more(app, "编辑与迁移 > 导入带骨骼的模型…");
    app.wait_for("id:report").unwrap();
}

fn import(app: &mut Headless, file: &Path) {
    choose(app, file);
    app.press("text:预览变更").unwrap();
    confirm(app);
    // 导入后显示整个模型并打开时间轴
    app.wait_for("label:动作").unwrap();
}

fn action<'a>(c: &'a Catalog, name: &str) -> &'a openbrf_studio::warband::Sequence {
    let found = c.roster.actions.iter().find(|a| a.name == name);
    &found.unwrap_or_else(|| panic!("没有动作 {name}")).variants[0]
}

pub(super) fn a_rigged_model_is_checked_imported_and_replaced(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let original = copy.files();
    let mut app = start(&copy.root, None);
    choose(&mut app, &file);
    // 文件里 24 个关节去掉两个空的根，三段动画，三角面数取自 GLB
    app.wait_for("id:report >> text:/22 根骨骼.*576 个三角面/")
        .unwrap();
    for clip in ["Survey", "Walk", "Run"] {
        app.wait_for(&format!("id:dialog >> text:{clip}")).unwrap();
    }
    assert!(copy.files() == original, "检查不能改动文件");
    // 文件以厘米计，换成一米高，去掉一段动画
    app.press("id:dialog >> text:高度").unwrap();
    app.type_text("label:高度（米）", "1").unwrap();
    app.press("label:导入动画 Survey").unwrap();
    app.wait_for("id:report >> text:/ 1.00 米/").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review").unwrap();
    assert!(copy.files() == original, "预览不能改动文件");
    confirm(&mut app);

    let after = copy.open();
    let skeleton = after.skeletons.iter().find(|s| s.record.name == "skel_fox");
    assert_eq!(skeleton.unwrap().record.bones.len(), 22);
    let mesh = after.meshes.iter().find(|m| m.record.name == "fox");
    let bounds = mesh.unwrap().record.bounds.as_ref().unwrap();
    assert!((bounds.max[2] - bounds.min[2] - 1.).abs() < 0.01);
    assert_eq!(action(&after, "fox_walk").animation, "fox_walk");
    assert!(!after.roster.actions.iter().any(|a| a.name == "fox_survey"));
    let numbers =
        |c: &Catalog| -> Vec<String> { c.roster.actions.iter().map(|a| a.name.clone()).collect() };
    let before = numbers(&after);

    // 导入后直接看到会动的模型
    app.wait_for("label:播放或暂停动作").unwrap();
    app.wait_for("id:bones >> text:b_Hip_01").unwrap();

    // 同名文件默认替换上次的模型，沿用当时的设置，编号不变
    choose(&mut app, &file);
    app.wait_for("text:替换 fox").unwrap();
    app.wait_for("id:report >> text:/ 1.00 米/").unwrap();
    app.clear("label:高度（米）").unwrap();
    app.type_text("label:高度（米）", "2").unwrap();
    app.wait_for("id:report >> text:/ 2.00 米/").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    let after = copy.open();
    assert_eq!(numbers(&after), before);
    let meshes = after.meshes.iter().filter(|m| m.record.name == "fox");
    let sizes: Vec<_> = meshes
        .map(|m| m.record.bounds.as_ref().unwrap())
        .map(|b| b.max[2] - b.min[2])
        .collect();
    assert_eq!(sizes.len(), 1);
    assert!((sizes[0] - 2.).abs() < 0.02);

    for _ in 0..2 {
        more(&mut app, "编辑与迁移 > 撤销资源操作…");
        confirm(&mut app);
    }
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

/// GLB 里 b_Head_05 绑定时的位置，换成 BRF 坐标后按一米高缩放。
const HEAD: [f32; 3] = [0., 0.4575, 0.7684];

pub(super) fn bones_show_their_number_and_place(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let (mut app, pictures) = open(&copy.root, None);
    choose(&mut app, &file);
    app.press("id:dialog >> text:高度").unwrap();
    app.type_text("label:高度（米）", "1").unwrap();
    app.wait_for("id:report >> text:/ 1.00 米/").unwrap();
    pictures.take(&mut app, "import");
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review").unwrap();
    pictures.take(&mut app, "review");
    confirm(&mut app);

    app.wait_for("label:骨骼列表 >> text:b_Neck_04").unwrap();
    app.press("label:动作").unwrap();
    app.press("role:option >> text:绑定姿势").unwrap();
    app.press("label:骨骼列表 >> text:b_Neck_04").unwrap();
    app.wait_for("id:bones >> text:/b_Spine02_03/ >> nth=0")
        .unwrap();
    app.press("label:骨骼列表 >> text:b_Head_05").unwrap();
    // 父骨骼可以点击
    app.wait_for("id:bones >> text:/^b_Neck_04  #/").unwrap();
    let texts = app
        .screen()
        .match_texts("id:bones >> text:/^-?\\d\\.\\d{3}$/");
    let place: Vec<f32> = texts.unwrap().iter().map(|t| t.parse().unwrap()).collect();
    for (shown, known) in place.iter().zip(HEAD) {
        assert!((shown - known).abs() < 0.03, "{place:?} 应为 {HEAD:?}");
    }
    assert_eq!(place.len(), 3);
    pictures.take(&mut app, "bones");
}

/// 导入、核对、骨骼和时间轴都没有漏译，解析库的提示也用英文。
pub(super) fn the_rig_screens_are_in_english(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let start = Start {
        module: Some(copy.root.clone()),
        ..Start::default()
    };
    let (mut app, pictures) = Pictures::open(window(start, "en-US"));
    let english = |app: &Headless| {
        let left: Vec<_> = app.screen().texts().into_iter().filter(chinese).collect();
        assert!(left.is_empty(), "英文界面还有中文 {left:?}");
    };
    app.on_open_dialog(vec![file]).unwrap();
    app.press("label:More").unwrap();
    app.choose_menu_item("Edit and transfer > Import rigged model…")
        .unwrap();
    app.wait_for("id:report >> text:/22 bones.*576 triangles/")
        .unwrap();
    english(&app);
    pictures.take(&mut app, "english-import");
    app.press("text:Split into parts").unwrap();
    app.wait_for("id:report >> text:/ parts/").unwrap();
    english(&app);
    pictures.take(&mut app, "english-machine");
    app.press("text:Split into parts").unwrap();
    app.wait_for("text:Raise bone limit").unwrap();
    app.press("text:Register as race").unwrap();
    app.wait_for("id:grips").unwrap();
    english(&app);
    pictures.take(&mut app, "english-grips");
    app.press("text:Register as race").unwrap();
    app.wait_for("id:report >> text:/22 bones/").unwrap();
    app.press("text:Preview changes").unwrap();
    app.wait_for("id:review").unwrap();
    english(&app);
    app.press("text:Confirm and save").unwrap();
    app.wait_for("label:Bone list >> text:b_Neck_04").unwrap();
    app.press("label:Bone list >> text:b_Neck_04").unwrap();
    app.press("text:Edit action").unwrap();
    app.wait_for("id:cut").unwrap();
    english(&app);
    pictures.take(&mut app, "english-bones");
}

/// 骨骼过多时说明原因，打开合并或放宽上限后可以导入。
pub(super) fn too_many_bones_are_merged_on_request(corpus: &Path) {
    let Some(file) = rig("Xbot.glb") else { return };
    let copy = Copy::new(corpus);
    let (mut app, pictures) = open(&copy.root, None);
    app.on_open_dialog(vec![file]).unwrap();
    more(&mut app, "编辑与迁移 > 导入带骨骼的模型…");
    app.wait_for("text:/67 根骨骼，上限是 64。.*「放宽骨骼上限」.*「合并多余骨骼」/")
        .unwrap();
    pictures.take(&mut app, "too-many");
    app.press("id:dialog >> text:合并多余骨骼").unwrap();
    app.wait_for("id:report >> text:/^64 根骨骼/").unwrap();
    app.wait_for("id:report >> text:/只能用于 WSE2/").unwrap();
    pictures.take(&mut app, "merged");
    app.press("id:dialog >> text:合并多余骨骼").unwrap();
    app.press("id:dialog >> text:放宽骨骼上限").unwrap();
    app.wait_for("id:report >> text:/^67 根骨骼/").unwrap();
    app.wait_for("id:report >> text:/limits 插件/").unwrap();
    pictures.take(&mut app, "raised");
    // 导入后能看到会动的模型，再次导入时沿用这个上限
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    app.wait_for("label:播放或暂停动作").unwrap();
    app.wait_for("id:bones").unwrap();
    pictures.take(&mut app, "raised-view");
    let saved = copy.open().creatures().remove(0).settings;
    assert_eq!(saved.options.max_bones, 255);
}

/// 按窗口的取景方式算出骨骼在视口里的位置，再从窗口点中它。
pub(super) fn the_view_picks_bones_and_drags_capsules(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let (mut app, _) = open(&copy.root, None);
    import(&mut app, &file);
    app.wait_for("label:骨骼列表 >> text:b_Hip_01").unwrap();
    let c = copy.open();
    let id = c.meshes.iter().position(|m| m.record.name == "fox");
    let mut scene = c.rig_scene(&[id.unwrap()], None).unwrap();
    let survey = c.motion("fox_survey", 22, None).unwrap();
    scene.pose(Some(&survey), None, 0.).unwrap();
    let view = app
        .screen()
        .layout("label:三维视口")
        .unwrap()
        .unwrap()
        .bounds;
    let (width, height) = (view.size.width.0, view.size.height.0);
    let mut camera = Camera::new(width / height);
    camera.frame(&[&scene], -45., false);
    camera.zoom(1.07);
    let joints = scene.joints();
    let bone = joints.iter().position(|j| j.name == "b_LeftFoot02_018");
    // BRF 坐标到视图坐标，见 docs/rendering.md
    let p = joints[bone.unwrap()].position.to_array();
    let at = camera.project(Vec3::new(-p[0], p[2], p[1])).unwrap();
    let place = |x: f32, y: f32| point(px(x * width), px(y * height));
    app.press_at("label:三维视口", place(at.x, at.y)).unwrap();
    app.wait_for("id:bones >> text:/^b_LeftFoot01_017  #/")
        .unwrap();

    // 语料没有本体的受击范围文件时，只核对选中
    if c.bodies("skel_fox").unwrap().is_none() {
        return println!("设置 WARBAND_DIR 后还会核对拖动");
    }
    scene.marks.selected = bone;
    scene.marks.capsules = c.bodies("skel_fox").unwrap().unwrap().capsules;
    let shape = scene.marks.capsules[bone.unwrap()].unwrap();
    let end = scene.grips(&camera).unwrap()[1].1;
    let end = camera.project(end).unwrap();
    let id = app.screen().id("label:三维视口").unwrap();
    let mouse = |x: f32, y: f32| {
        let at = place(x, y);
        MouseEvent::new(
            at,
            view.origin + at,
            Modifiers::default(),
            Some(MouseButton::Left),
        )
    };
    let engine = app.engine().control();
    let press = PressEvent {
        position: place(end.x, end.y),
        ..PressEvent::default()
    };
    engine.dispatch_event(id, EventKind::PressDown, EventPayload::Press(press));
    for step in 1..=5 {
        let y = end.y - 0.02 * step as f32;
        engine.dispatch_event(
            id,
            EventKind::MouseMove,
            EventPayload::Mouse(mouse(end.x, y)),
        );
    }
    let moved = scene
        .drag_grip(&camera, Grip::To, end.x, end.y - 0.1)
        .unwrap();
    let field = |app: &Headless, label: &str| -> f32 {
        let text = app
            .screen()
            .input_text(&format!("id:bones >> label:{label}"));
        text.unwrap().unwrap().parse().unwrap()
    };
    app.wait_for("id:bones >> text:还原").unwrap();
    for (label, value) in ["终点 X", "终点 Y", "终点 Z"].into_iter().zip(moved.to) {
        assert!(
            (field(&app, label) - value).abs() < 2e-3,
            "{label} 应为 {value}"
        );
    }
    assert!((field(&app, "起点 X") - shape.from[0]).abs() < 1e-3);

    // 导入的模型连同说明文件一起更新，其他骨骼不变
    app.press("id:bones >> text:预览变更").unwrap();
    confirm(&mut app);
    let after = copy.open().bodies("skel_fox").unwrap().unwrap().capsules;
    for (i, (old, new)) in scene.marks.capsules.iter().zip(&after).enumerate() {
        if Some(i) == bone {
            let pairs = new.unwrap().to.into_iter().zip(moved.to);
            assert!(pairs.into_iter().all(|(a, b)| (a - b).abs() < 1e-3));
        } else {
            assert_eq!(old, new, "第 {i} 根骨骼不应变化");
        }
    }
    let saved = copy.open().creatures().remove(0).settings;
    assert_eq!(
        saved.bodies.keys().collect::<Vec<_>>(),
        ["b_LeftFoot02_018"]
    );
}

/// 登记成种族和坐骑，属性来自选中的坐骑。
pub(super) fn a_model_becomes_a_race_and_a_mount(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let c = copy.open();
    let horse = c.roster.items.iter().find(|i| i.slot == "horse").unwrap();
    let mut app = start(&copy.root, None);
    choose(&mut app, &file);
    app.press("id:dialog >> text:登记成种族").unwrap();
    app.press("id:dialog >> label:坐骑").unwrap();
    let option = format!("role:option >> text:{}  {}", horse.name, horse.id);
    app.wait_for(&option).unwrap();
    app.press(&option).unwrap();
    app.wait_for("id:dialog >> label:背高（米）").unwrap();
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:/skins\\.txt$/").unwrap();
    confirm(&mut app);
    let after = copy.open();
    let race = after.roster.skins.iter().find(|s| s.name == "fox");
    assert_eq!(race.unwrap().skeleton, "skel_fox");
    let mount = after.roster.items.iter().find(|i| i.id == "itm_fox");
    let mount = mount.unwrap();
    assert_eq!((mount.kind, mount.price), (horse.kind, horse.price));
    assert_eq!(mount.index, after.roster.items.len() - 1, "新物品加在表尾");
}

/// 头和手用哪根骨骼可以看到、改选，朝向不对时一次转正。
pub(super) fn a_race_shows_its_head_and_hands(corpus: &Path) {
    let Some(file) = rig("Soldier.glb") else {
        return;
    };
    let copy = Copy::new(corpus);
    let original = copy.files();
    let (mut app, pictures) = open(&copy.root, None);
    choose(&mut app, &file);
    assert!(
        app.screen().id("id:grips").is_err(),
        "没有登记成种族时不显示"
    );
    app.press("id:dialog >> text:登记成种族").unwrap();
    for bone in ["Head", "LeftHand", "RightHand"] {
        app.wait_for(&format!("id:grips >> text:/^自动 · .*{bone}$/"))
            .unwrap();
    }
    pictures.take(&mut app, "grips");
    // Soldier 面朝后方
    app.press("id:grips >> text:再转 180 度").unwrap();
    let turn = app.screen().input_text("id:dialog >> label:转动角度");
    assert_eq!(turn.unwrap(), Some("180"));
    app.wait_for("id:report").unwrap();
    assert!(!app.shows("模型没有面朝前方。"));

    app.press("id:grips >> label:头").unwrap();
    app.press("role:option >> text:/Neck$/ >> nth=0").unwrap();
    app.wait_for("id:grips >> text:/^(mixamorig:)?Neck$/")
        .unwrap();
    app.wait_for("id:report").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    app.wait_for("label:动作").unwrap();
    let saved = copy.open().creatures().remove(0).settings;
    assert!(saved.race && saved.options.turn.abs() == 180.);
    assert!(saved.grips.head.unwrap().ends_with("Neck"));
    assert_eq!(saved.grips.left_hand, None, "没有改选的仍按名称判断");
    let c = copy.open();
    let rig = c.skeletons.iter().find(|s| s.record.name == "skel_soldier");
    // 引擎把头盔挂在 9 号骨骼
    assert!(rig.unwrap().record.bones[9].name.ends_with("Neck"));

    // 重新导入时记得选过的骨骼，仍能换回自动
    choose(&mut app, &file);
    app.wait_for("id:grips >> text:/^(mixamorig:)?Neck$/")
        .unwrap();
    app.press("id:grips >> label:头").unwrap();
    app.press("role:option >> text:/^自动/").unwrap();
    app.wait_for("id:grips >> text:/^自动 · .*Head$/").unwrap();
    app.press("text:关闭").unwrap();
    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

/// 硬模型拆成场景物件，重新导入时保持原来的零件和编号。
pub(super) fn a_machine_is_split_into_parts(corpus: &Path) {
    let Some(file) = rig("RobotExpressive.glb") else {
        return;
    };
    let copy = Copy::new(corpus);
    let original = copy.files();
    let props = || -> Vec<String> {
        let text = fs::read(copy.root.join("scene_props.txt")).unwrap();
        let text = String::from_utf8_lossy(&text).into_owned();
        let words = text.lines().filter_map(|l| l.split_whitespace().next());
        let names = words.filter(|w| w.starts_with("spr_"));
        names.map(str::to_owned).collect()
    };
    let old = props();
    let (mut app, pictures) = open(&copy.root, None);
    choose(&mut app, &file);
    app.press("id:dialog >> text:登记成种族").unwrap();
    app.press("id:dialog >> text:拆成零件").unwrap();
    app.wait_for("id:report >> text:/个零件/").unwrap();
    assert!(!app.shows("登记成种族"), "机械不能登记成种族");
    assert!(!app.shows("动作名"), "机械没有动作表");
    assert!(app.screen().id("id:dialog >> label:坐骑").is_err());
    app.press("id:dialog >> text:高度").unwrap();
    app.type_text("label:高度（米）", "2").unwrap();
    app.wait_for("id:report >> text:/ 2.00 米/").unwrap();
    app.press("label:导入动画 Dance").unwrap();
    pictures.take(&mut app, "machine");
    app.press("text:预览变更").unwrap();
    app.wait_for("id:review >> text:场景物件 · 新增").unwrap();
    app.wait_for("id:review >> text:碰撞体 · 新增 >> nth=0")
        .unwrap();
    assert!(copy.files() == original, "预览不能改动文件");
    confirm(&mut app);
    // 写入后打开第一个零件
    app.wait_for("text:/robotexpressive_p0/ >> nth=0").unwrap();
    let new = props();
    assert_eq!(new[..old.len()], old[..], "原有场景物件的编号不能变");
    assert!(new.len() > old.len() + 5);
    let saved = copy.open().machines().remove(0).settings;
    assert!(saved.machine && !saved.race);
    assert!(!saved.options.clips.is_empty() && !saved.options.clips.contains(&"Dance".into()));

    choose(&mut app, &file);
    app.wait_for("text:替换 robotexpressive").unwrap();
    app.wait_for("id:report >> text:/个零件.* 2.00 米/")
        .unwrap();
    assert!(!app.shows("拆成零件"), "已导入的机械不能改成别的种类");
    app.clear("label:高度（米）").unwrap();
    app.type_text("label:高度（米）", "3").unwrap();
    app.wait_for("id:report >> text:/ 3.00 米/").unwrap();
    app.press("text:预览变更").unwrap();
    confirm(&mut app);
    assert_eq!(props(), new);
    let again = copy.open().machines().remove(0).settings;
    assert!(!again.options.clips.contains(&"Dance".into()));

    for _ in 0..2 {
        more(&mut app, "编辑与迁移 > 撤销资源操作…");
        confirm(&mut app);
    }
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

/// 拖进窗口的文件按类型打开对应的导入。
pub(super) fn dropped_files_open_the_matching_import(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let mut app = start(corpus, None);
    let uri = |path: &Path| format!("file:///{}", path.display()).replace('\\', "/");
    app.drop_files("id:browser", vec![uri(&file)]).unwrap();
    app.wait_for("id:report >> text:/22 根骨骼/").unwrap();
    app.press("text:关闭").unwrap();
    let texture = fs::read_dir(corpus.join("Textures")).unwrap();
    let mut texture = texture.map(|f| f.unwrap().path());
    let texture = texture.find(|f| f.extension().is_some_and(|e| e == "dds"));
    let texture = PathBuf::from(
        texture
            .unwrap()
            .to_str()
            .unwrap()
            .trim_start_matches(r"\\?\"),
    );
    app.drop_files("id:browser", vec![uri(&texture)]).unwrap();
    app.wait_for("text:导入 DDS").unwrap();
}

pub(super) fn an_action_is_cut_on_the_timeline(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let (mut app, pictures) = open(&copy.root, None);
    import(&mut app, &file);
    app.press("label:动作").unwrap();
    app.press("role:option >> text:fox_walk").unwrap();
    app.press("text:编辑动作").unwrap();
    app.wait_for("id:cut >> text:/fox_walk.*第 0 到 21 帧/")
        .unwrap();
    for (label, value) in [
        ("起始帧", "3"),
        ("结束帧", "15"),
        ("时长（秒）", "0.5"),
        ("声音点 1", "0.4"),
    ] {
        app.clear(&format!("id:cut >> label:{label}")).unwrap();
        app.type_text(&format!("id:cut >> label:{label}"), value)
            .unwrap();
    }
    // 播放位置在起点，事件加在第 3 帧
    app.type_text("id:cut >> label:事件名", "footstep").unwrap();
    app.press("id:cut >> text:添加在第 3 帧").unwrap();
    app.wait_for("id:cut >> text:footstep · 3").unwrap();
    let shown = app.screen().input_text("id:cut >> label:起始帧");
    assert_eq!(shown.unwrap(), Some("3"));
    pictures.take(&mut app, "timeline");
    let (original, before) = (copy.files(), copy.open());
    app.press("id:cut >> text:预览变更").unwrap();
    app.wait_for("id:review").unwrap();
    assert!(copy.files() == original, "预览不能改动文件");
    confirm(&mut app);

    let after = copy.open();
    let row = action(&after, "fox_walk");
    assert_eq!((row.start, row.end, row.seconds), (3, 15, 0.5));
    assert_eq!(
        row.sounds().map(|s| (s * 10.).round()).collect::<Vec<_>>(),
        [4.]
    );
    let card = fs::read_to_string(copy.root.join("lua/creatures/fox.lua")).unwrap();
    assert!(
        card.contains(r#"events = { { 0.0000, "footstep" } }"#),
        "{card}"
    );
    // 没有改动的循环和过渡保持原样
    assert!(row.cyclic());
    assert_eq!(row.blend(), action(&before, "fox_walk").blend());
    // 其他动作没有变
    assert_eq!(action(&after, "fox_run").start, 0);
    // 写入后仍停在这个动作，事件已经读回来
    app.wait_for("id:cut >> text:footstep · 3").unwrap();

    // 只改结束帧时，时长和声音点也不变
    app.clear("id:cut >> label:结束帧").unwrap();
    app.type_text("id:cut >> label:结束帧", "12").unwrap();
    app.press("id:cut >> text:预览变更").unwrap();
    confirm(&mut app);
    let again = copy.open();
    let again = action(&again, "fox_walk");
    assert_eq!((again.start, again.end, again.seconds), (3, 12, 0.5));
    assert_eq!((again.flags, again.sounds), (row.flags, row.sounds));

    for _ in 0..2 {
        more(&mut app, "编辑与迁移 > 撤销资源操作…");
        confirm(&mut app);
    }
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}

/// 从一段动画里截出攻击动作，原来的动作不变。
pub(super) fn a_range_becomes_a_new_action(corpus: &Path) {
    let Some(file) = rig("Fox.glb") else { return };
    let copy = Copy::new(corpus);
    let (mut app, pictures) = open(&copy.root, None);
    import(&mut app, &file);
    let before = copy.open();
    app.press("label:动作").unwrap();
    app.press("role:option >> text:fox_survey").unwrap();
    app.press("text:编辑动作").unwrap();
    app.wait_for("id:cut >> text:/fox_survey/").unwrap();
    for (label, value) in [("起始帧", "10"), ("结束帧", "30"), ("时长（秒）", "0.6")] {
        app.clear(&format!("id:cut >> label:{label}")).unwrap();
        app.type_text(&format!("id:cut >> label:{label}"), value)
            .unwrap();
    }
    // 已有的名称不会被覆盖
    app.type_text("id:cut >> label:存成新动作", "fox_run")
        .unwrap();
    app.press("id:cut >> text:预览变更").unwrap();
    app.wait_for("text:/已经有动作 fox_run/").unwrap();
    app.press("text:关闭").unwrap();
    app.clear("id:cut >> label:存成新动作").unwrap();
    app.type_text("id:cut >> label:存成新动作", "Fox_bite")
        .unwrap();
    pictures.take(&mut app, "new-action");
    app.press("id:cut >> text:预览变更").unwrap();
    confirm(&mut app);

    let after = copy.open();
    let bite = action(&after, "fox_bite");
    assert_eq!((bite.start, bite.end, bite.seconds), (10, 30, 0.6));
    assert!(!bite.cyclic(), "攻击只播一遍");
    let (old, new) = (action(&before, "fox_survey"), action(&after, "fox_survey"));
    assert_eq!(
        (new.start, new.end, new.seconds, new.flags),
        (old.start, old.end, old.seconds, old.flags)
    );
    let card = fs::read_to_string(copy.root.join("lua/creatures/fox.lua")).unwrap();
    assert!(card.contains(r#"["attack"] = "fox_bite""#), "{card}");
}

/// 动作表里原有的动作只改自己的一行。语料的动作用到本体的动画，需要 WARBAND_DIR。
pub(super) fn a_module_action_changes_only_its_row(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    if !c.summary.game_found {
        return println!("跳过，设置 WARBAND_DIR 后再测");
    }
    let troop = c.roster.troops.iter().find(|t| t.level > 0).unwrap();
    let view = json!({"page": "troop", "id": troop.index});
    let (mut app, pictures) = open(&copy.root, Some(view));
    app.press("text:动作").unwrap();
    app.press("label:动作").unwrap();
    app.press("role:option >> text:向前行走").unwrap();
    app.press("text:编辑动作").unwrap();
    app.wait_for("id:cut >> text:/man_walk/").unwrap();
    app.press("text:骨骼").unwrap();
    app.wait_for("label:骨骼列表 >> text:abdomen").unwrap();
    app.press("label:骨骼列表 >> text:thigh.L").unwrap();
    app.wait_for("id:bones >> label:半径").unwrap();
    pictures.take(&mut app, "troop");
    assert!(!app.shows("事件"), "只有导入的模型才有事件");
    let before = fs::read_to_string(copy.root.join("actions.txt")).unwrap();
    app.clear("id:cut >> label:结束帧").unwrap();
    app.type_text("id:cut >> label:结束帧", "20").unwrap();
    app.press("id:cut >> text:循环").unwrap();
    app.press("id:cut >> text:预览变更").unwrap();
    confirm(&mut app);
    let after = fs::read_to_string(copy.root.join("actions.txt")).unwrap();
    let changed: Vec<_> = before
        .lines()
        .zip(after.lines())
        .filter(|(a, b)| a != b)
        .collect();
    assert_eq!(changed.len(), 1, "{changed:?}");
    let words: Vec<_> = changed[0].1.split_whitespace().collect();
    // 805306628 去掉循环标志 0x10000000
    assert_eq!(words[1..5], ["man_walk", "0", "20", "536871172"]);
}

pub(super) fn hit_capsules_are_edited_and_written(corpus: &Path) {
    let copy = Copy::new(corpus);
    let c = copy.open();
    if !c.summary.game_found {
        return println!("跳过，设置 WARBAND_DIR 后再测");
    }
    let base = c.bodies("skel_human").unwrap().unwrap();
    assert!(!base.own);
    let bone = |c: &Catalog, name: &str| {
        let human = c.skeletons.iter().find(|s| s.record.name == "skel_human");
        let mut bones = human.unwrap().record.bones.iter();
        bones.position(|b| b.name == name).unwrap()
    };
    let original = copy.files();
    let troop = c.roster.troops.iter().find(|t| t.level > 0).unwrap();
    let view = json!({"page": "troop", "id": troop.index});
    let (mut app, pictures) = open(&copy.root, Some(view));
    app.press("text:骨骼").unwrap();
    app.press("label:骨骼列表 >> text:head").unwrap();
    app.clear("id:bones >> label:半径").unwrap();
    app.type_text("id:bones >> label:半径", "0.25").unwrap();
    pictures.take(&mut app, "capsules");
    app.press("label:骨骼列表 >> text:forearm.R").unwrap();
    app.press("id:bones >> text:去掉").unwrap();
    app.wait_for("id:bones >> text:这根骨骼不受击。").unwrap();
    app.press("id:bones >> text:预览变更").unwrap();
    confirm(&mut app);
    let after = copy.open().bodies("skel_human").unwrap().unwrap();
    assert!(after.own, "本体的文件复制到模组再修改");
    for (i, (old, new)) in base.capsules.iter().zip(&after.capsules).enumerate() {
        if i == bone(&c, "head") {
            assert_eq!(new.unwrap().radius, 0.25);
            assert_eq!(new.unwrap().from, old.unwrap().from);
        } else if i == bone(&c, "forearm.R") {
            assert!(new.is_none());
        } else {
            assert_eq!(old, new, "第 {i} 根骨骼不应变化");
        }
    }
    more(&mut app, "编辑与迁移 > 撤销资源操作…");
    confirm(&mut app);
    assert!(copy.files() == original, "撤销后与原文件逐字节相同");
}
