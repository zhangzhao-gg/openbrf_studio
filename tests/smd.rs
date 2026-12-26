/*
 * [INPUT]: 真实 MOD swconquest 自带的骨架、蒙皮和动画，独立计算的 facts/smd.json
 * [OUTPUT]: SMD 导出数值、导入后还原程度与骨骼对应的断言
 * [POS]: SMD 读写的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use glam::{DQuat, DVec3, EulerRot};
use openbrf_studio::{
    Catalog,
    transfer::{Plan, Request, transfer},
};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

/// 只带资源包的 swconquest 副本，启用它在 module.ini 中注释掉的自带骨架，不需要游戏本体。
fn module() -> Option<tempfile::TempDir> {
    let base = Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus/swconquest");
    let required = std::env::var("OPENBRF_CORPUS_REQUIRED").unwrap_or_default();
    let Ok(ini) = fs::read_to_string(base.join("module.ini")) else {
        assert!(
            !required.split(',').any(|n| n == "swconquest"),
            "缺少语料 swconquest"
        );
        eprintln!("跳过，运行 scripts/corpus.sh swconquest 后再测");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("Resource");
    fs::create_dir(&target).unwrap();
    let files = fs::read_dir(base.join("Resource")).unwrap();
    let files = files.map(|e| e.unwrap().path()).filter(|p| p.is_file());
    for file in files {
        fs::copy(&file, target.join(file.file_name().unwrap())).unwrap();
    }
    let line = "load_mod_resource = swconquest.skeletons";
    assert!(ini.contains(&format!("#{line}")));
    fs::write(
        dir.path().join("module.ini"),
        ini.replace(&format!("#{line}"), line),
    )
    .unwrap();
    Some(dir)
}

fn facts() -> Value {
    serde_json::from_str(include_str!("facts/smd.json")).unwrap()
}

/// 按 Valve 文档读取的 SMD。
struct Smd {
    bones: Vec<(String, i32)>,
    poses: BTreeMap<i32, Vec<[f64; 6]>>,
    corners: Vec<Vec<f64>>,
    materials: Vec<String>,
}

fn read(text: &str) -> Smd {
    let section = |name: &str| {
        let start = format!("\n{name}\n");
        let body = text.split_once(&start).map_or("", |(_, rest)| rest);
        body.lines().take_while(|l| *l != "end").collect::<Vec<_>>()
    };
    let numbers = |line: &str| {
        let words = line.split_whitespace();
        words.map(|w| w.parse().unwrap()).collect::<Vec<f64>>()
    };
    let bone = |line: &&str| {
        let parts: Vec<_> = line.split('"').collect();
        (parts[1].to_owned(), parts[2].trim().parse().unwrap())
    };
    let mut poses: BTreeMap<i32, Vec<[f64; 6]>> = BTreeMap::new();
    let mut time = 0;
    for line in section("skeleton") {
        if let Some(next) = line.strip_prefix("time ") {
            time = next.parse().unwrap();
        } else {
            let row = numbers(line)[1..].try_into().unwrap();
            poses.entry(time).or_default().push(row);
        }
    }
    let faces = section("triangles");
    Smd {
        bones: section("nodes").iter().map(bone).collect(),
        poses,
        corners: faces
            .chunks(4)
            .flat_map(|f| &f[1..])
            .map(|l| numbers(l))
            .collect(),
        materials: faces.chunks(4).map(|f| f[0].to_owned()).collect(),
    }
}

/// 每根骨骼上同一个局部点的世界位置，位置和朝向错一个都会不同。
/// OpenBRF 的 SMD 交换骨骼局部 X、Y 轴并反转 Z 轴，参照值按 BRF 的局部轴计算。
fn probes(smd: &Smd, time: i32) -> Vec<[f64; 3]> {
    let point = DVec3::new(0.2, 0.1, -0.3) * 10.;
    let mut world: Vec<(DQuat, DVec3)> = vec![];
    for (row, (_, parent)) in smd.poses[&time].iter().zip(&smd.bones) {
        let [x, y, z, a, b, c] = *row;
        let turn = DQuat::from_euler(EulerRot::ZYX, c, b, a);
        let place = DVec3::new(x, y, z);
        let (base, origin) = match parent {
            -1 => (DQuat::IDENTITY, DVec3::ZERO),
            p => world[*p as usize],
        };
        world.push((base * turn, origin + base * place));
    }
    let tip = |(turn, origin): &(DQuat, DVec3)| (*origin + *turn * point).to_array();
    world.iter().map(tip).collect()
}

fn close(actual: &[f64], expected: &Value, tolerance: f64, what: &str) {
    let expected: Vec<f64> = serde_json::from_value(expected.clone()).unwrap();
    assert_eq!(actual.len(), expected.len(), "{what}");
    let same = actual.iter().zip(&expected);
    let same = same.map(|(a, b)| (a - b).abs()).fold(0., f64::max) <= tolerance;
    assert!(same, "{what}：{actual:?} 应为 {expected:?}");
}

fn mesh(c: &Catalog, name: &str) -> usize {
    c.meshes.iter().position(|m| m.record.name == name).unwrap()
}

#[test]
fn exported_meshes_match_the_archive() {
    let Some(dir) = module() else { return };
    let (c, facts) = (Catalog::open(dir.path(), None).unwrap(), facts());
    let skeleton = facts["skeleton"].as_str();
    for (name, want) in facts["meshes"].as_object().unwrap() {
        let (text, _) = c.smd(&[mesh(&c, name)], 0, skeleton).unwrap();
        let smd = read(&text);
        let count = smd.corners.len() as f64;
        let column = |i: usize| smd.corners.iter().map(move |v| v[i]);
        let range = |from: usize, fold: fn(f64, f64) -> f64| -> Vec<f64> {
            let axes = from..from + 3;
            axes.map(|i| column(i).reduce(fold).unwrap()).collect()
        };
        let mean = |axes: std::ops::Range<usize>| -> Vec<f64> {
            axes.map(|i| column(i).sum::<f64>() / count).collect()
        };
        assert_eq!(
            smd.corners.len(),
            3 * want["triangles"].as_u64().unwrap() as usize
        );
        assert!(
            smd.materials.iter().all(|m| want["material"] == **m),
            "{name}"
        );
        close(&range(1, f64::min), &want["min"], 0.002, name);
        close(&range(1, f64::max), &want["max"], 0.002, name);
        close(&mean(1..4), &want["mean"], 0.002, name);
        close(&mean(4..7), &want["normal"], 0.002, name);
        close(&mean(7..9), &want["uv"], 0.002, name);
        let mut weights: BTreeMap<&str, f64> = BTreeMap::new();
        for pair in smd.corners.iter().flat_map(|v| v[10..].chunks(2)) {
            *weights.entry(&smd.bones[pair[0] as usize].0).or_default() += pair[1];
        }
        let want: BTreeMap<String, f64> = serde_json::from_value(want["weights"].clone()).unwrap();
        assert!(weights.keys().eq(want.keys()), "{name}");
        let same = |(bone, total): (&&str, &f64)| (total - want[*bone]).abs() < 0.02;
        assert!(
            weights.iter().all(same),
            "{name}：{weights:?} 应为 {want:?}"
        );
    }
}

#[test]
fn exported_animations_reach_the_same_pose() {
    let Some(dir) = module() else { return };
    let (c, facts) = (Catalog::open(dir.path(), None).unwrap(), facts());
    for (name, want) in facts["motions"].as_object().unwrap() {
        let id = c.animations.iter().position(|a| a.record.name == *name);
        let (text, _) = c
            .motion_smd(id.unwrap(), facts["skeleton"].as_str())
            .unwrap();
        let smd = read(&text);
        // 时间 0 是骨架的初始姿势，动画从 1 开始
        assert_eq!(smd.poses.len() as u64, want["frames"].as_u64().unwrap() + 1);
        close(
            probes(&smd, 0).as_flattened(),
            &flat(&facts["rest"]),
            0.003,
            "初始姿势",
        );
        for (time, pose) in want["poses"].as_object().unwrap() {
            let time: i32 = time.parse().unwrap();
            let actual = probes(&smd, time + 1);
            close(
                actual.as_flattened(),
                &flat(pose),
                0.003,
                &format!("{name} 第 {time} 帧"),
            );
        }
    }
}

fn flat(rows: &Value) -> Value {
    let rows = rows.as_array().unwrap().iter();
    rows.flat_map(|r| r.as_array().unwrap().clone()).collect()
}

fn request(file: &Path, name: &str, skeleton: Option<&str>) -> Request {
    serde_json::from_value(json!({
        "op": "smd", "archive": "from_blender.brf", "create": true,
        "file": file, "name": name, "skeleton": skeleton
    }))
    .unwrap()
}

fn import(c: &Catalog, request: &Request) -> anyhow::Result<Plan> {
    let plan = transfer(c, request, None)?;
    transfer(c, request, json!(plan)["token"].as_str())
}

/// 逐个三角面顶点展开，去掉导入时合并顶点带来的编号差异。
fn corners(c: &Catalog, id: usize) -> Vec<(Vec<f32>, BTreeMap<u16, f32>)> {
    let geo = c.geometry(id).unwrap();
    let corner = |&i: &u32| {
        let i = i as usize;
        let place = [
            &geo.positions[i * 3..][..3],
            &geo.normals[i * 3..][..3],
            &geo.uv[i * 2..][..2],
        ];
        let links = (i * 4..i * 4 + 4).filter(|&k| geo.weights[k] > 0.);
        let links = links.map(|k| (geo.joints[k], geo.weights[k]));
        (place.concat(), links.collect())
    };
    geo.indices.iter().map(corner).collect()
}

fn same_shape(a: &[(Vec<f32>, BTreeMap<u16, f32>)], b: &[(Vec<f32>, BTreeMap<u16, f32>)]) -> bool {
    let near = |a: f32, b: f32| (a - b).abs() < 1e-3;
    a.len() == b.len()
        && a.iter().zip(b).all(|(a, b)| {
            a.0.iter().zip(&b.0).all(|(a, b)| near(*a, *b))
                && a.1
                    .iter()
                    .all(|(bone, w)| near(*w, b.1.get(bone).copied().unwrap_or(0.)))
        })
}

/// 把文件里的骨骼编号倒过来，模拟三维软件重新排列骨骼后的导出。
fn renumbered(text: &str) -> String {
    let count = read(text).bones.len() as i32;
    let other = |id: &str| (count - 1 - id.parse::<i32>().unwrap()).to_string();
    let (nodes, rest) = text.split_once("end\n").unwrap();
    let mut rows: Vec<_> = nodes.lines().skip(2).collect();
    rows.reverse();
    let mut out = String::from("version 1\nnodes\n");
    for row in rows {
        let parts: Vec<_> = row.split('"').collect();
        let parent = parts[2].trim();
        let parent = if parent == "-1" {
            "-1".into()
        } else {
            other(parent)
        };
        out += &format!("{} \"{}\" {parent}\n", other(parts[0].trim()), parts[1]);
    }
    out += "end\n";
    let (skeleton, triangles) = rest.split_once("triangles\n").unwrap();
    for line in skeleton.lines() {
        match line.split_once(' ') {
            Some((id, pose)) if id != "time" => out += &format!("{} {pose}\n", other(id)),
            _ => out += &format!("{line}\n"),
        }
    }
    out += "triangles\n";
    for line in triangles.lines() {
        let mut words: Vec<_> = line.split_whitespace().map(str::to_owned).collect();
        if words.len() > 9 {
            for i in std::iter::once(0).chain((10..words.len()).step_by(2)) {
                words[i] = other(&words[i]);
            }
        }
        out += &format!("{}\n", words.join(" "));
    }
    out
}

#[test]
fn imported_meshes_keep_their_shape_and_follow_bone_names() {
    let Some(dir) = module() else { return };
    let c = Catalog::open(dir.path(), None).unwrap();
    let facts = facts();
    let skeleton = facts["skeleton"].as_str();
    let name = "arena_tunicG_padded.lod1";
    let original = corners(&c, mesh(&c, name));
    let (text, _) = c.smd(&[mesh(&c, name)], 0, skeleton).unwrap();
    let file = dir.path().join("edited.smd");
    fs::write(&file, renumbered(&text)).unwrap();
    import(&c, &request(&file, "edited_tunic", skeleton)).unwrap();

    let c = Catalog::open(dir.path(), None).unwrap();
    let id = mesh(&c, "edited_tunic");
    assert!(same_shape(&corners(&c, id), &original));
    assert_eq!(c.trace(id).unwrap().mesh.material, "arena_tunicG_padded");
}

#[test]
fn imported_animations_keep_every_frame() {
    let Some(dir) = module() else { return };
    let c = Catalog::open(dir.path(), None).unwrap();
    let facts = facts();
    let skeleton = facts["skeleton"].as_str();
    let find = |c: &Catalog, name: &str| c.animations.iter().position(|a| a.record.name == name);
    let original = c.clip(find(&c, "swy_b2_walk").unwrap()).unwrap();
    let (text, _) = c
        .motion_smd(find(&c, "swy_b2_walk").unwrap(), skeleton)
        .unwrap();
    let file = dir.path().join("walk.smd");
    fs::write(&file, text).unwrap();
    import(&c, &request(&file, "edited_walk", skeleton)).unwrap();

    let c = Catalog::open(dir.path(), None).unwrap();
    let edited = c.clip(find(&c, "edited_walk").unwrap()).unwrap();
    assert_eq!(edited.rotations.len(), original.rotations.len());
    for (a, b) in edited
        .rotations
        .iter()
        .flatten()
        .zip(original.rotations.iter().flatten())
    {
        assert_eq!(a.0, b.0);
        // 四元数取反后是同一个旋转
        let dot: f32 = a.1.iter().zip(&b.1).map(|(a, b)| a * b).sum();
        assert!(
            dot.abs() > 0.99999,
            "第 {} 帧 {:?} 应为 {:?}",
            a.0,
            a.1,
            b.1
        );
    }
    for (a, b) in edited.translation.iter().zip(&original.translation) {
        assert_eq!(a.0, b.0);
        assert!(a.1.iter().zip(&b.1).all(|(a, b)| (a - b).abs() < 1e-4));
    }
}

#[test]
fn imports_that_cannot_be_bound_are_refused() {
    let Some(dir) = module() else { return };
    let c = Catalog::open(dir.path(), None).unwrap();
    let facts = facts();
    let skeleton = facts["skeleton"].as_str();
    let (text, _) = c
        .smd(&[mesh(&c, "arena_tunicG_padded.lod1")], 0, skeleton)
        .unwrap();
    let file = dir.path().join("broken.smd");
    let refused = |text: String| {
        fs::write(&file, text).unwrap();
        let plan = transfer(&c, &request(&file, "broken", skeleton), None);
        format!("{:#}", plan.err().expect("应当拒绝"))
    };
    let error = refused(text.replace("\"thorax\"", "\"Bip01 Spine2\""));
    assert!(error.contains("没有骨骼 Bip01 Spine2"), "{error}");
    let error = refused(text.replace("arena_tunicG_padded", "blender_material"));
    assert!(error.contains("没有材质 blender_material"), "{error}");
    let error = refused(text[..text.len() / 2].to_owned());
    assert!(error.contains("行") || error.contains("不完整"), "{error}");
}

/// 装配时的姿势和游戏骨架不同，进游戏后模型会错位，要在写入前指出。
#[test]
fn a_different_bind_pose_is_reported() {
    let Some(dir) = module() else { return };
    let c = Catalog::open(dir.path(), None).unwrap();
    let source = mesh(&c, "arena_tunicG_padded.lod1");
    let file = dir.path().join("wookiee.smd");
    let warnings = |bound: &str, target: &str| {
        let (text, _) = c.smd(&[source], 0, Some(bound)).unwrap();
        fs::write(&file, text).unwrap();
        let plan = transfer(&c, &request(&file, "tunic", Some(target)), None).unwrap();
        json!(plan)["warnings"].to_string()
    };
    let human = "skel_human_original";
    assert!(warnings("skel_wookiee", human).contains("初始姿势与骨架"));
    assert!(!warnings(human, human).contains("初始姿势与骨架"));
}

/// 没有原版人物骨架时，几副骨架骨骼数相同、体型不同，不能替用户挑一副。
#[test]
fn an_ambiguous_skeleton_has_to_be_named() {
    let Some(dir) = module() else { return };
    let c = Catalog::open_explicit(dir.path(), None).unwrap();
    let error = c.smd(&[mesh(&c, "arena_tunicG_padded.lod1")], 0, None);
    let error = error.unwrap_err().to_string();
    assert!(
        error.contains("skel_ewok") && error.contains("skel_human_original"),
        "{error}"
    );
}
