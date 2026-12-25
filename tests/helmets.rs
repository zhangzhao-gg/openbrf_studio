/*
 * [INPUT]: undead-calradia 的真实头盔，swconquest 自带的人物骨架
 * [OUTPUT]: 错位头盔的诊断、修正结果和无误报的断言
 * [POS]: 头盔挂接检查的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use glam::{Mat3, Vec3};
use openbrf_studio::{Catalog, edit::Request, resources};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const RIG: &str = "swconquest.skeletons.brf";
const HUMAN: &str = "skel_human_original";
/// 固定在头骨上的单件头盔，模型在 MOD 自己的资源包里。
const HELMET: &str = "itm_sub_helm2";

fn corpus(name: &str) -> Option<PathBuf> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus");
    let found = Some(base.join(name)).filter(|p| p.join("module.ini").is_file());
    let required = std::env::var("OPENBRF_CORPUS_REQUIRED").unwrap_or_default();
    assert!(
        found.is_some() || !required.split(',').any(|n| n == name),
        "缺少语料 {name}"
    );
    found
}

/// 带文本表和人物骨架的 undead-calradia 副本，不需要游戏本体。
fn module() -> Option<tempfile::TempDir> {
    let (source, rig) = (corpus("undead-calradia")?, corpus("swconquest")?);
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("Resource")).unwrap();
    let list = |folder: &Path| fs::read_dir(folder).unwrap().map(|e| e.unwrap().path());
    for file in list(&source).filter(|p| p.is_file()) {
        fs::copy(&file, dir.path().join(file.file_name().unwrap())).unwrap();
    }
    for file in list(&source.join("Resource")).filter(|p| p.is_file()) {
        let name = file.file_name().unwrap();
        fs::copy(&file, dir.path().join("Resource").join(name)).unwrap();
    }
    fs::copy(
        rig.join("Resource").join(RIG),
        dir.path().join("Resource").join(RIG),
    )
    .unwrap();
    // swconquest 的原版人物骨架改过名，让角色使用它
    let skins = dir.path().join("skins.txt");
    let text = fs::read_to_string(&skins).unwrap();
    fs::write(&skins, text.replace("skel_human", HUMAN)).unwrap();
    let ini = dir.path().join("module.ini");
    let line = format!("\nload_mod_resource = {}\n", RIG.trim_end_matches(".brf"));
    let mut bytes = fs::read(&ini).unwrap();
    bytes.extend(line.as_bytes());
    fs::write(&ini, bytes).unwrap();
    Some(dir)
}

fn helmets(c: &Catalog) -> Vec<Value> {
    let report = resources::check(c, false).unwrap();
    let issues = report["issues"].as_array().unwrap().iter();
    issues.filter(|i| i["type"] == "helmet").cloned().collect()
}

fn part(c: &Catalog) -> usize {
    let item = c.roster.items.iter().find(|it| it.id == HELMET).unwrap();
    item.model("default").unwrap().parts[0]
}

fn transform(root: &Path, rotate: &Value, offset: &Value) {
    let c = Catalog::open(root, None).unwrap();
    let mesh = &c.meshes[part(&c)];
    let request: Request = serde_json::from_value(json!({
        "archive": c.summary.archives[mesh.source].file, "op": "transform",
        "mesh": mesh.record.name, "scale": 1.0, "rotate": rotate, "offset": offset
    }))
    .unwrap();
    let plan = c.edit(&request, None).unwrap();
    c.edit(&request, Some(&plan.token)).unwrap();
}

/// 改写物品标志中的挂接方式。
fn attach(root: &Path, item: &str, mask: u64) {
    let path = root.join("item_kinds1.txt");
    let table = fs::read_to_string(&path).unwrap();
    let line = table
        .lines()
        .find(|l| l.split(' ').any(|w| w == item))
        .unwrap();
    let mut words: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
    let models: usize = words[3].parse().unwrap();
    let flags = &mut words[4 + 2 * models];
    *flags = (flags.parse::<u64>().unwrap() & !0xf00 | mask).to_string();
    fs::write(
        &path,
        table.replacen(line, &format!(" {}", words.join(" ")), 1),
    )
    .unwrap();
}

#[test]
fn working_modules_have_no_misplaced_helmets() {
    let modules = ["gekokujo", "undead-calradia", "persistent-kingdoms", "1866"];
    for root in modules.into_iter().filter_map(corpus) {
        let c = Catalog::open(&root, None).unwrap();
        let heads = c.roster.items.iter().filter(|it| it.slot == "head");
        assert!(heads.count() > 100, "{}", root.display());
        assert_eq!(helmets(&c), Vec::<Value>::new(), "{}", root.display());
    }
}

/// 从三维软件导出时忘了换到头骨坐标，是论坛上最常见的错位。
#[test]
fn a_helmet_modelled_at_head_height_is_found_and_fixed() {
    let Some(dir) = module() else { return };
    let before = Catalog::open(dir.path(), None).unwrap();
    let original = before.geometry(part(&before)).unwrap().positions;
    // 参照：沿父骨骼逐级相乘，得到头骨在模型空间的位置和朝向
    let mut skeletons = before.skeletons.iter().map(|s| &s.record);
    let bones = &skeletons.find(|s| s.name == HUMAN).unwrap().bones;
    let mut at = bones.iter().position(|b| b.name == "head").unwrap() as i32;
    let (mut turn, mut origin) = (Mat3::IDENTITY, Vec3::ZERO);
    while let Some(bone) = usize::try_from(at).ok().map(|i| &bones[i]) {
        let axes = Mat3::from_cols_array(&bone.axes);
        origin = Vec3::from(bone.position) + axes * origin;
        turn = axes * turn;
        at = bone.parent;
    }
    assert!((1.5..1.7).contains(&origin.z), "头骨在 {origin}");
    let (z, y, x) = turn.to_euler(glam::EulerRot::ZYX);
    let rotate = json!([x.to_degrees(), y.to_degrees(), z.to_degrees()]);
    transform(dir.path(), &rotate, &json!(origin.to_array()));

    let broken = Catalog::open(dir.path(), None).unwrap();
    let raised = broken.geometry(part(&broken)).unwrap().positions;
    let top = raised.chunks(3).map(|p| p[2]).fold(f32::MIN, f32::max);
    assert!(
        (1.6..2.1).contains(&top),
        "模型应在头部高度，实际最高 {top}"
    );
    let found = helmets(&broken);
    let issue = found
        .iter()
        .find(|i| broken.roster.items[i["item"].as_u64().unwrap() as usize].id == HELMET);
    let issue = issue.expect("应报告错位的头盔");
    assert!(issue["error"].as_str().unwrap().contains("头骨坐标"));
    let fix = &issue["fix"];
    assert_eq!(fix["meshes"].as_array().unwrap().len(), 1);
    assert_eq!(fix["skeleton"], HUMAN);
    transform(dir.path(), &fix["rotate"], &fix["offset"]);

    let fixed = Catalog::open(dir.path(), None).unwrap();
    assert_eq!(helmets(&fixed), Vec::<Value>::new());
    let restored = fixed.geometry(part(&fixed)).unwrap().positions;
    let away = restored.iter().zip(&original).map(|(a, b)| (a - b).abs());
    let away = away.fold(0., f32::max);
    assert!(away < 0.001, "修正后与原模型相差 {away} 米");
}

#[test]
fn flags_that_contradict_the_model_are_explained() {
    let Some(dir) = module() else { return };
    // 绑定骨架的头盔去掉标志，固定在头骨上的头盔加上标志
    attach(dir.path(), "itm_elite_cavalary_coif", 0);
    attach(dir.path(), HELMET, 0xf00);
    let c = Catalog::open(dir.path(), None).unwrap();
    let found = helmets(&c);
    let about = |id: &str| {
        let row = |i: &&Value| c.roster.items[i["item"].as_u64().unwrap() as usize].id == id;
        found
            .iter()
            .find(row)
            .unwrap_or_else(|| panic!("没有报告 {id}"))
    };
    assert_eq!(found.len(), 2);
    let bound = about("itm_elite_cavalary_coif");
    assert!(bound["error"].as_str().unwrap().contains("加上这个标志"));
    assert!(bound["fix"].is_null(), "改标志即可，不需要移动模型");
    let fixed = about(HELMET);
    assert!(
        fixed["error"]
            .as_str()
            .unwrap()
            .contains("去掉物品的这个标志")
    );
}

/// 同一个 MOD 里还有伊沃克人和兰克兽的骨架，用它们算出的数值会让头盔偏离头部。
#[test]
fn no_values_are_given_without_the_wearers_skeleton() {
    let Some(dir) = module() else { return };
    let skins = dir.path().join("skins.txt");
    let text = fs::read_to_string(&skins).unwrap();
    fs::write(&skins, text.replace(HUMAN, "skel_not_loaded")).unwrap();
    transform(dir.path(), &json!([0., 0., 0.]), &json!([0., 0., 1.6]));
    let found = helmets(&Catalog::open(dir.path(), None).unwrap());
    assert_eq!(found.len(), 1);
    assert!(found[0]["fix"].is_null());
}
