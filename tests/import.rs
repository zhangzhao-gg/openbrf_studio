/*
 * [INPUT]: scripts/models.sh 下载的公开模型，独立计算的 facts/models.json
 * [OUTPUT]: 导入后的骨架、蒙皮和动画与原模型一致，拒绝无法使用的模型
 * [POS]: 外来骨架导入的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
#[path = "support/module.rs"]
mod module;

use glam::{DMat3, DMat4, DQuat, DVec3};
use module::{apply, changed, sample, snapshot, undo, writable};
use openbrf_studio::{
    Catalog,
    transfer::{Request, transfer},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
};

const HEIGHT: f64 = 1.8;

fn model(name: &str) -> Option<PathBuf> {
    sample(&format!("models/{name}"), "models")
}

/// 只有一个空资源表的模组。
fn empty() -> (tempfile::TempDir, Catalog) {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("Resource")).unwrap();
    fs::write(dir.path().join("module.ini"), "module_name = Test\n").unwrap();
    let catalog = Catalog::open(dir.path(), None).unwrap();
    (dir, catalog)
}

fn request(file: &Path, name: &str, settings: &Value) -> Request {
    let archive = format!("{name}.brf");
    serde_json::from_value(json!({
        "op": "model", "archive": archive, "create": true, "file": file, "name": name, "import": settings
    }))
    .unwrap()
}

/// 导入后的模型：每个三角面顶点的静止位置和权重，与骨架、动画。
struct Rig {
    corners: Vec<(DVec3, Vec<(usize, f64)>)>,
    /// 每个三角面角的法线和贴图坐标。
    looks: Vec<(DVec3, [f64; 2])>,
    bones: Vec<(i32, DMat3, DVec3)>,
}

impl Rig {
    fn open(c: &Catalog, name: &str) -> Self {
        let skeleton = format!("skel_{name}");
        let skeleton = c
            .skeletons
            .iter()
            .find(|s| s.record.name == skeleton)
            .unwrap();
        let bones = skeleton.record.bones.iter().map(|b| {
            let axes = DMat3::from_cols_slice(&b.axes.map(f64::from));
            (b.parent, axes, DVec3::from_array(b.position.map(f64::from)))
        });
        let (mut corners, mut looks) = (vec![], vec![]);
        for (id, mesh) in c.meshes.iter().enumerate() {
            let own = mesh.record.name.split('.').next() == Some(name);
            if !own {
                continue;
            }
            let geo = c.geometry(id).unwrap();
            for &i in &geo.indices {
                let i = i as usize;
                let point = std::array::from_fn(|k| f64::from(geo.positions[i * 3 + k]));
                let normal = std::array::from_fn(|k| f64::from(geo.normals[i * 3 + k]));
                let uv = std::array::from_fn(|k| f64::from(geo.uv[i * 2 + k]));
                looks.push((DVec3::from_array(normal), uv));
                let links = (i * 4..i * 4 + 4)
                    .map(|k| (usize::from(geo.joints[k]), f64::from(geo.weights[k])));
                corners.push((
                    DVec3::from_array(point),
                    links.filter(|l| l.1 > 0.).collect(),
                ));
            }
        }
        Self {
            corners,
            looks,
            bones: bones.collect(),
        }
    }

    /// 贴图坐标和法线的统计，与 reference/gltf.py 的 moments 相同。
    fn moments(&self, center: DVec3) -> Vec<f64> {
        let mut sums = [0.; 17];
        for ((point, _), (normal, [u, v])) in self.corners.iter().zip(&self.looks) {
            let place = (*point - center) / HEIGHT;
            let mut row = vec![*u, *v, u * u, v * v, u * v];
            for part in [place * *u, place * *v, *normal, *normal * place] {
                row.extend(part.to_array());
            }
            for (sum, value) in sums.iter_mut().zip(row) {
                *sum += value;
            }
        }
        sums.map(|sum| sum / self.corners.len() as f64).to_vec()
    }

    /// 每根骨骼在模型空间的朝向和位置。turns 为空时是静止姿势。
    fn world(&self, turns: &[DQuat], shift: DVec3) -> Vec<(DMat3, DVec3)> {
        let mut out: Vec<(DMat3, DVec3)> = vec![];
        for (i, (parent, axes, position)) in self.bones.iter().enumerate() {
            let turn = turns
                .get(i)
                .map_or(*axes, |q| DMat3::from_quat(q.normalize()));
            out.push(match usize::try_from(*parent) {
                Ok(p) => (out[p].0 * turn, out[p].1 + out[p].0 * *position),
                Err(_) => (turn, *position + shift),
            });
        }
        out
    }

    /// 带动皮肤的骨骼。
    fn skinned(&self) -> BTreeSet<usize> {
        let links = self.corners.iter().flat_map(|c| &c.1);
        links.map(|l| l.0).collect()
    }

    fn pose(&self, turns: &[DQuat], shift: DVec3) -> Vec<DVec3> {
        let (rest, now) = (self.world(&[], DVec3::ZERO), self.world(turns, shift));
        let place = |(point, links): &(DVec3, Vec<(usize, f64)>)| {
            let part = |&(b, w): &(usize, f64)| {
                let local = rest[b].0.transpose() * (*point - rest[b].1);
                (now[b].1 + now[b].0 * local) * w
            };
            links.iter().map(part).sum()
        };
        self.corners.iter().map(place).collect()
    }
}

/// 表面积、散布、重心和最低、最高点，与 reference/gltf.py 的定义相同。
fn summary(points: &[DVec3]) -> (f64, f64, DVec3, f64, f64) {
    let faces = points.as_chunks::<3>().0.iter();
    let faces: Vec<_> = faces
        .map(|f| {
            (
                (f[1] - f[0]).cross(f[2] - f[0]).length() / 2.,
                (f[0] + f[1] + f[2]) / 3.,
            )
        })
        .collect();
    let area: f64 = faces.iter().map(|f| f.0).sum();
    let center = faces.iter().map(|f| f.1 * f.0).sum::<DVec3>() / area;
    let spread = faces
        .iter()
        .map(|f| (f.1 - center).length_squared() * f.0)
        .sum::<f64>();
    let heights = points.iter().map(|p| p.z);
    let low = heights.clone().fold(f64::MAX, f64::min);
    let high = heights.fold(f64::MIN, f64::max);
    (area, (spread / area).sqrt(), center, low, high)
}

fn bones(c: &Catalog, name: &str) -> Vec<String> {
    let skeleton = format!("skel_{name}");
    let mut all = c.skeletons.iter();
    let skeleton = all.find(|s| s.record.name == skeleton).unwrap();
    let names = skeleton.record.bones.iter().map(|b| b.name.clone());
    names.collect()
}

/// 独立计算的参照值，见 reference/gltf.py。
fn facts(name: &str) -> Value {
    let all: Value = serde_json::from_str(include_str!("facts/models.json")).unwrap();
    all[name].clone()
}

fn same_as_the_source(name: &str, race: bool) {
    let Some(file) = model(&format!("{name}.glb")) else {
        return;
    };
    compare(&file, &facts(name), &json!({"reduce": true}), race, 0.);
}

/// 贴图坐标和法线。没有法线的模型由导入时补上，参照值里是 0。
fn same_corners(name: &str, rig: &Rig, center: DVec3, want: &Value, rough: f64) {
    let want: Vec<f64> = serde_json::from_value(want.clone()).unwrap();
    let plain = want[11..].iter().all(|v| *v == 0.);
    let count = if plain { 11 } else { want.len() };
    let found = rig.moments(center);
    for (i, (found, want)) in found.iter().zip(&want).take(count).enumerate() {
        assert!(
            (found - want).abs() < 1e-3 + rough,
            "{name} 第 {i} 项贴图坐标或法线：{found:.5} 应为 {want:.5}"
        );
    }
}

/// 导入一个文件，和参照值逐项比较。`rough` 是文件本身比参照的模型粗糙多少，单位米。
fn compare(file: &Path, facts: &Value, options: &Value, race: bool, rough: f64) -> Value {
    let name = &file.file_stem().unwrap().to_string_lossy().into_owned();
    let mut settings = json!({"options": options, "race": race});
    settings["options"]["height"] = json!(HEIGHT);
    // 登记成种族时骨骼要重新编号，动作不能变
    let dir = if race {
        let Some(dir) = writable("gekokujo") else {
            return Value::Null;
        };
        dir
    } else {
        empty().0
    };
    let c = Catalog::open(dir.path(), None).unwrap();
    let plan = json!(apply(&c, &request(file, "it", &settings)).unwrap());
    let c = Catalog::open(dir.path(), None).unwrap();
    let rig = Rig::open(&c, "it");
    assert_eq!(
        rig.corners.len() as u64,
        3 * facts["triangles"].as_u64().unwrap()
    );

    let rest = summary(&rig.pose(&[], DVec3::ZERO));
    let near = |what: &str, actual: f64, want: &Value, slack: f64| {
        let want = want.as_f64().unwrap() * HEIGHT;
        assert!(
            (actual - want).abs() <= slack + rough,
            "{name} {what}：{actual:.4} 应为 {want:.4}，允许 {slack:.4}"
        );
    };
    near("静止散布", rest.1, &facts["rest"]["spread"], 0.001);
    assert!(
        (rest.4 - rest.3 - HEIGHT).abs() < 0.001,
        "{name} 高度 {}",
        rest.4 - rest.3
    );
    same_corners(name, &rig, rest.2, &facts["corners"], rough);

    let report = &plan["report"]["clips"];
    for (number, (clip, want)) in facts["clips"].as_object().unwrap().iter().enumerate() {
        let track = report
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == **clip);
        let track = track.unwrap_or(&report[number]);
        // 换算损失由导入报告给出。参照值证明实际偏差没有超过它。
        let slack = track["error_cm"].as_f64().unwrap() / 100. + 0.002;
        let id = c.animations.iter().position(|a| {
            let wanted = clip
                .to_lowercase()
                .replace(|x: char| !x.is_ascii_alphanumeric(), "_");
            let wanted = wanted.trim_start_matches('_');
            a.record.name == format!("it_{wanted}")
                || clip == "0" && a.record.name.starts_with("it_")
        });
        let data = c
            .clip(id.unwrap_or_else(|| panic!("{name} 没有动画 {clip}")))
            .unwrap();
        assert_eq!(
            data.translation.len() as u64,
            want["frames"].as_u64().unwrap() + 1,
            "{name} {clip} 帧数"
        );
        for row in want["poses"].as_array().unwrap() {
            let frame = row[0].as_u64().unwrap() as usize;
            let turns: Vec<_> = data
                .rotations
                .iter()
                .map(|t| DQuat::from_array(t[frame].1.map(f64::from)))
                .collect();
            let shift = DVec3::from_array(data.translation[frame].1.map(f64::from));
            let now = summary(&rig.pose(&turns, shift));
            let what = |part: &str| format!("{clip} 第 {frame} 帧{part}");
            near(&what("散布"), now.1, &row[2], slack);
            for axis in 0..3 {
                near(
                    &what("重心"),
                    now.2[axis] - rest.2[axis],
                    &row[3 + axis],
                    slack,
                );
            }
            near(&what("最低点"), now.3 - rest.3, &row[6], slack);
            near(&what("最高点"), now.4 - rest.3, &row[7], slack);
        }
    }
    let shapes = plan["report"]["shapes"].as_array().unwrap();
    for (i, shape) in shapes.iter().enumerate() {
        let far = displacement(&c, i as u32 + 1);
        let want = facts["shapes"][shape.as_str().unwrap()].as_f64().unwrap() * HEIGHT;
        assert!(
            (far - want).abs() < want * 0.01,
            "{name} 形变 {shape} 平均移动 {far:.6}，应为 {want:.6}"
        );
    }
    plan
}

/// 一种形变让三角面角平均移动多远。
fn displacement(c: &Catalog, frame: u32) -> f64 {
    let (mut total, mut count) = (0., 0);
    for (id, mesh) in c.meshes.iter().enumerate() {
        if mesh.record.morphs == 0 {
            continue;
        }
        let (still, moved) = (c.geometry(id).unwrap(), c.frame(id, frame).unwrap());
        for &i in &still.indices {
            let at = |v: &[f32]| glam::Vec3::from_slice(&v[i as usize * 3..]);
            total += f64::from(at(&still.positions).distance(at(&moved.positions)));
            count += 1;
        }
    }
    total / f64::from(count)
}

macro_rules! models {
    ($($test:ident: $name:literal),+ $(,)?) => {$(
        #[test]
        fn $test() {
            same_as_the_source($name, false);
            same_as_the_source($name, true);
        }
    )+};
}
models! {
    a_quadruped_moves_like_the_source: "Fox",
    a_skinned_human_moves_like_the_source: "CesiumMan",
    hard_parts_on_bones_move_like_the_source: "BrainStem",
    a_robot_with_shapes_moves_like_the_source: "RobotExpressive",
    a_soldier_moves_like_the_source: "Soldier",
    a_model_with_too_many_bones_moves_like_the_source: "Xbot",
    a_model_whose_head_becomes_the_root_moves_like_the_source: "shark",
    a_model_stored_as_integers_moves_like_the_source: "Bee",
}

/// 动作表里每个动作的名称，和第一个变体用的动画、起止帧。
fn actions(root: &Path) -> Vec<(String, Vec<String>)> {
    let text = fs::read_to_string(root.join("actions.txt")).unwrap();
    let mut lines = text.lines().skip(1);
    let mut out = vec![];
    while let Some(head) = lines.next() {
        let words: Vec<_> = head.split_whitespace().collect();
        let Some(rows) = words.last().and_then(|n| n.parse().ok()) else {
            break;
        };
        let rows: Vec<_> = lines.by_ref().take(rows).collect();
        let first = rows
            .first()
            .unwrap_or(&"")
            .split_whitespace()
            .map(str::to_owned);
        out.push((words[0].to_owned(), first.collect()));
    }
    out
}

/// skins.txt、item_kinds1.txt 开头的条目数。
fn counted(root: &Path, file: &str) -> usize {
    let text = fs::read(root.join(file)).unwrap();
    let text = String::from_utf8_lossy(&text).into_owned();
    text.lines().nth(1).unwrap().trim().parse().unwrap()
}

/// 引擎按编号找头和拿武器的手，编号写在程序里。
#[test]
fn a_humanoid_gets_the_bone_numbers_the_engine_uses() {
    for (file, turn, hand, thigh) in [
        ("Soldier.glb", 180., "RightHand", "LeftUpLeg"),
        ("RobotExpressive.glb", 0., "Palm2.R", "UpperLeg.L"),
    ] {
        let (Some(file), Some(dir)) = (model(file), writable("gekokujo")) else {
            return;
        };
        let c = Catalog::open(dir.path(), None).unwrap();
        let settings = json!({"options": {"height": HEIGHT, "turn": turn}, "race": true});
        let plan = json!(apply(&c, &request(&file, "it", &settings)).unwrap());
        let c = Catalog::open(dir.path(), None).unwrap();
        let (names, rig) = (bones(&c, "it"), Rig::open(&c, "it"));
        let grips = &plan["report"]["grips"];
        assert_eq!(
            (&grips["head"], &grips["right_hand"]),
            (&json!(names[9]), &json!(hand))
        );
        assert_eq!(
            names[9].to_lowercase().trim_end_matches(char::is_numeric),
            "head",
            "{names:?}"
        );
        assert_eq!(
            (names[14].as_str(), names[19].as_str()),
            ("point_left", "point_right")
        );
        assert_eq!(
            (names[1].as_str(), &grips["split"]),
            (thigh, &json!(true)),
            "{names:?}"
        );
        assert!(grips.get("turn").is_none(), "{grips}");
        // 静止时刀身朝正前方，刀柄在手腕前面几厘米；头盔上方朝上
        let world = rig.world(&[], DVec3::ZERO);
        let wrist = names
            .iter()
            .position(|n| *n == grips["right_hand"].as_str().unwrap())
            .unwrap();
        assert!(
            world[19].0.y_axis.y > 0.9,
            "刀身朝向 {:?}",
            world[19].0.y_axis
        );
        let reach = world[19].1.distance(world[wrist].1);
        assert!((reach - 0.063).abs() < 0.002, "{reach}");
        assert!(world[9].0.y_axis.z > 0.999 && world[9].0.z_axis.y > 0.999);
        // 走路只管腿，上半身留给攻击
        let all = fs::read_to_string(dir.path().join("actions.txt")).unwrap();
        let walk = all
            .lines()
            .find(|l| l.trim_start().to_lowercase().starts_with("it_walk"))
            .unwrap();
        assert_eq!(
            walk.split_whitespace()
                .nth(1)
                .unwrap()
                .parse::<u32>()
                .unwrap()
                & 0x100,
            0x100,
            "{walk}"
        );
    }
}

#[test]
fn a_model_facing_backwards_is_noticed() {
    let (Some(file), Some(dir)) = (model("Soldier.glb"), writable("gekokujo")) else {
        return;
    };
    let c = Catalog::open(dir.path(), None).unwrap();
    let plan = transfer(&c, &request(&file, "it", &json!({"race": true})), None).unwrap();
    assert_eq!(
        json!(plan)["report"]["grips"]["turn"]
            .as_f64()
            .unwrap()
            .abs(),
        180.
    );
}

#[test]
fn a_race_and_a_mount_are_added_after_everything_else_and_undone() {
    let (Some(file), Some(dir)) = (model("Fox.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let before = snapshot(root);
    let old = actions(root);
    let (skins, items) = (counted(root, "skins.txt"), counted(root, "item_kinds1.txt"));
    let c = Catalog::open(root, None).unwrap();
    let mount = c
        .roster
        .items
        .iter()
        .find(|i| i.id == "itm_saddle_horse")
        .unwrap();
    let settings = json!({"options": {"height": 1.1}, "race": true, "mount": mount.id});
    apply(&c, &request(&file, "fox", &settings)).unwrap();

    // 脚本按编号引用动作、种族和物品，原有条目的位置不能变
    let new = actions(root);
    assert_eq!(new[..old.len()], old[..]);
    let added: Vec<_> = new[old.len()..].iter().map(|a| a.0.as_str()).collect();
    for name in ["fox_survey", "fox_walk", "fox_run"] {
        assert!(added.contains(&name), "没有动作 {name}：{added:?}");
    }
    assert!(
        added.iter().any(|a| a.starts_with("fox_ride_")),
        "没有骑手动作"
    );
    assert_eq!(counted(root, "skins.txt"), skins + 1);
    assert_eq!(counted(root, "item_kinds1.txt"), items + 1);
    let text = String::from_utf8_lossy(&fs::read(root.join("actions.txt")).unwrap()).into_owned();
    assert_eq!(text.lines().next().unwrap().trim(), new.len().to_string());

    // 给游戏里的插件看的说明文件
    let card = fs::read_to_string(root.join("lua/creatures/fox.lua")).unwrap();
    for part in [
        "skeleton = \"skel_fox\"",
        &format!("race = {skins}"),
        "mount = \"itm_fox\"",
        "\"fox_walk\"",
    ] {
        assert!(card.contains(part), "说明文件里没有 {part}：\n{card}");
    }
    let bodies = fs::read_to_string(root.join("Data/skeleton_bodies.xml")).unwrap();
    let own = bodies
        .split("name=\"skel_fox\"")
        .nth(1)
        .unwrap()
        .split("</Skeleton>")
        .next()
        .unwrap();
    // 每根骨骼一条，顺序与骨架相同
    let c = Catalog::open(root, None).unwrap();
    let bones = &bones(&c, "fox");
    assert_eq!(own.matches("<Bone ").count(), bones.len());
    // 上下坡时引擎固定转动坐骑的 8、13、18、22 号骨骼，少于 23 根会写到内存外面
    let skinned = Rig::open(&c, "fox").skinned();
    assert!(bones.len() >= 23);
    for slope in [8, 13, 18, 22] {
        assert!(!skinned.contains(&slope), "{} 会在坡上变形", bones[slope]);
    }

    // 新条目读得回来
    assert!(c.roster.items.iter().any(|i| i.id == "itm_fox"));
    undo(root);
    assert_eq!(
        changed(&before, &snapshot(root)),
        Vec::<String>::new(),
        "撤销后没有还原"
    );
}

#[test]
fn importing_again_updates_in_place() {
    let (Some(file), Some(dir)) = (model("Fox.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let import = |settings: Value| {
        let c = Catalog::open(root, None).unwrap();
        let mut request = request(&file, "fox", &settings);
        request.create = !c.summary.archives.iter().any(|a| a.file == "fox.brf");
        json!(apply(&c, &request).unwrap())
    };
    import(json!({"options": {"height": 1.1}, "race": true}));
    let first = snapshot(root);
    let names: Vec<_> = actions(root).into_iter().map(|a| a.0).collect();

    let again = import(json!({"options": {"height": 1.1}, "race": true, "replace": true}));
    let rows = again["mapping"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["action"] == "update"), "{rows:?}");
    assert_eq!(
        changed(&first, &snapshot(root)),
        Vec::<String>::new(),
        "同样的设置改动了文件"
    );

    // 换了大小：编号不变，只有模型和胶囊不同
    import(json!({"options": {"height": 2.2}, "race": true, "replace": true}));
    assert_eq!(
        actions(root).into_iter().map(|a| a.0).collect::<Vec<_>>(),
        names
    );
    let changed = changed(&first, &snapshot(root));
    assert!(changed.contains(&"Resource/fox.brf".into()), "{changed:?}");
    assert!(!changed.contains(&"skins.txt".into()), "{changed:?}");

    // 没有 replace 时不覆盖同名内容
    let c = Catalog::open(root, None).unwrap();
    let mut request = request(&file, "fox", &json!({"race": true}));
    request.create = false;
    assert!(transfer(&c, &request, None).is_err());
}

/// 命令行重新导入时只写要改的参数，其余沿用上次的，种族和坐骑不会丢。
#[test]
fn importing_again_changes_only_what_is_said() {
    let (Some(file), Some(dir)) = (model("Fox.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let run = |args: &[&str]| -> Value {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
            .args(["--module", root.to_str().unwrap(), "--json", "import"])
            .args([file.to_str().unwrap(), "--name", "fox"])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let write = |args: &[&str]| {
        let token = run(args)["token"].as_str().unwrap().to_owned();
        run(&[args, &["--apply", &token]].concat())
    };
    write(&["--race", "--height", "1.2", "--archive", "animals.brf"]);
    let skins = fs::read(root.join("skins.txt")).unwrap();
    let again = write(&["--turn", "90", "--replace"]);
    // 仍写在原来的资源包，高度没有回到原大小
    let files = again["files"].to_string();
    assert!(files.contains("Resource/animals.brf"), "{files}");
    assert!(!files.contains("fox.brf"), "{files}");
    let c = Catalog::open(root, None).unwrap();
    let fox = &c.creatures()[0];
    let options = &fox.settings.options;
    assert_eq!((options.height, options.turn), (Some(1.2), 90.));
    assert!(fox.settings.race);
    // 种族那一行没有动，它用到的模型都还在
    assert_eq!(fs::read(root.join("skins.txt")).unwrap(), skins);
    let all: Vec<_> = c.meshes.iter().map(|m| m.record.name.as_str()).collect();
    for part in ["fox", "fox_no_head", "fox_no_handL"] {
        assert!(all.contains(&part), "缺少 {part}");
    }

    // 界面和请求里去掉种族、写错资源包时
    let mut other = request(
        &file,
        "fox",
        &json!({"options": {"height": 1.0}, "replace": true}),
    );
    other.create = false;
    other.archive = "animals.brf".into();
    let plan = apply(&c, &other).unwrap();
    assert!(plan.warnings.iter().any(|w| w.contains("保留了下来")));
    other.archive = "fox.brf".into();
    other.create = true;
    let c = Catalog::open(root, None).unwrap();
    let why = transfer(&c, &other, None).err().unwrap().to_string();
    assert!(why.contains("animals.brf"), "{why}");
}

#[test]
fn animations_named_in_chinese_get_a_number() {
    let (_dir, c) = empty();
    let model = stick(|g| {
        // 时刻取自顶点里的 0 和 1，朝向取自单位矩阵的前两列
        let all = g["accessors"].as_array_mut().unwrap();
        all.push(
            json!({"bufferView": 0, "byteOffset": 24, "componentType": 5126, "count": 2,
            "type": "SCALAR", "min": [0], "max": [1]}),
        );
        all.push(json!({"bufferView": 1, "componentType": 5126, "count": 2, "type": "VEC4"}));
        let clip = json!({"name": "行走", "samplers": [{"input": 4, "output": 5}],
            "channels": [{"sampler": 0, "target": {"node": 2, "path": "rotation"}}]});
        g["animations"] = json!([clip, clip]);
    });
    let file = model.path().join("stick.gltf");
    let plan = transfer(&c, &request(&file, "stick", &json!({})), None).unwrap();
    let names = plan.mapping.iter().filter(|m| m["kind"] == "animation");
    let names: Vec<_> = names.map(|m| m["to"].as_str().unwrap()).collect();
    // 第二段同名的动画叫“行走 2”
    assert_eq!(names, ["stick_1", "stick_2"]);
}

#[test]
fn action_ranges_events_and_hit_capsules_come_from_the_settings() {
    let (Some(file), Some(dir)) = (model("Fox.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let c = Catalog::open(root, None).unwrap();
    let settings = json!({
        "options": {"height": 1.1},
        "actions": [
            {"name": "fox_step", "clip": "Walk", "start": 2, "end": 12, "seconds": 0.5, "cyclic": false,
             "events": [{"name": "paw", "frame": 7}]},
        ],
        "uses": {"stand": "fox_step"},
        "bodies": {"b_Head_05": {"from": [0.1, 0.0, 0.0], "to": [0.3, 0.0, 0.0], "radius": 0.25}},
    });
    apply(&c, &request(&file, "fox", &settings)).unwrap();
    let all = actions(root);
    let (_, row) = all.iter().find(|a| a.0 == "fox_step").unwrap();
    // 时长、动画名、起止帧
    assert_eq!(
        (row[0].parse::<f64>().unwrap(), &row[2], &row[3]),
        (0.5, &"2".to_owned(), &"12".to_owned())
    );
    let card = fs::read_to_string(root.join("lua/creatures/fox.lua")).unwrap();
    // 第 7 帧在 2 到 12 的正中
    assert!(
        card.contains("{ 0.5000, \"paw\" }") || card.contains("{ 0.5, \"paw\" }"),
        "{card}"
    );
    assert!(card.contains("[\"stand\"] = \"fox_step\""), "{card}");
    let bodies = fs::read_to_string(root.join("Data/skeleton_bodies.xml")).unwrap();
    assert!(bodies.contains("0.25"), "{bodies}");

    // 以后还能单独改动作表和受击范围
    let c = Catalog::open(root, None).unwrap();
    let edit: Request = serde_json::from_value(json!({
        "op": "acts", "import": {"actions": [{"name": "fox_step", "start": 4, "end": 10, "seconds": 1.0}]}
    }))
    .unwrap();
    apply(&c, &edit).unwrap();
    let now = actions(root);
    let (_, row) = now.iter().find(|a| a.0 == "fox_step").unwrap();
    assert_eq!(
        (row[0].parse::<f64>().unwrap(), &row[2], &row[3]),
        (1., &"4".to_owned(), &"10".to_owned())
    );
    assert_eq!(now.len(), all.len());
}

#[test]
fn a_quadruped_keeps_its_front_legs_walking() {
    let (Some(file), Some(dir)) = (model("Fox.glb"), writable("gekokujo")) else {
        return;
    };
    let c = Catalog::open(dir.path(), None).unwrap();
    let plan = apply(&c, &request(&file, "fox", &json!({"race": true}))).unwrap();
    let grips = &plan.report.unwrap()["grips"];
    assert_eq!(
        (&grips["head"], &grips["split"]),
        (&json!("b_Head_05"), &json!(false))
    );
}

/// 动作头的 amf 标志，低 12 位是优先级。
fn master(root: &Path, name: &str) -> u32 {
    let text = String::from_utf8_lossy(&fs::read(root.join("actions.txt")).unwrap()).into_owned();
    let mut rows = text
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>());
    let row = rows.find(|r| r.len() == 4 && r[0] == name).unwrap();
    row[2].parse().unwrap()
}

#[test]
fn creatures_move_like_the_people_of_the_module() {
    const KEEP: u32 = 0x0400_0000;
    let (Some(file), Some(dir)) = (model("RobotExpressive.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let c = Catalog::open(root, None).unwrap();
    apply(&c, &request(&file, "robot", &json!({"race": true}))).unwrap();
    // 优先级高于原版走路的动作会让人物停在原地
    assert_eq!(master(root, "robot_idle"), master(root, "stand_man"));
    assert_eq!(master(root, "robot_walking"), master(root, "walk_forward"));
    assert_eq!(master(root, "robot_running"), master(root, "run_forward"));
    // 出拳压过走路，播完让出来，倒地后不再起来
    let punch = master(root, "robot_punch");
    let slash = master(root, "release_slashright_onehanded");
    assert_eq!(
        punch & 0xfff,
        slash & 0xfff,
        "优先级和原版不同时引擎打不出去"
    );
    assert!(punch & KEEP == 0, "{punch:x}");
    let death = master(root, "robot_death");
    assert!(
        death & 0xfff > punch & 0xfff && death & KEEP != 0,
        "{death:x}"
    );
    let card = fs::read_to_string(root.join("lua/creatures/robot.lua")).unwrap();
    for (wanted, action) in [
        ("stand", "idle"),
        ("walk", "walking"),
        ("run", "running"),
        ("attack", "punch"),
        ("death", "death"),
    ] {
        let line = format!("[\"{wanted}\"] = \"robot_{action}\"");
        assert!(card.contains(&line), "{line}\n{card}");
    }
}

#[test]
fn hard_models_become_machines_made_of_solid_parts() {
    let (Some(file), Some(dir)) = (model("RobotExpressive.glb"), writable("gekokujo")) else {
        return;
    };
    let root = dir.path();
    let props = |root: &Path| {
        let text =
            String::from_utf8_lossy(&fs::read(root.join("scene_props.txt")).unwrap()).into_owned();
        text.lines()
            .filter_map(|l| l.split_whitespace().next())
            .filter(|w| w.starts_with("spr_"))
            .map(str::to_owned)
            .collect::<Vec<_>>()
    };
    let old = props(root);
    let c = Catalog::open(root, None).unwrap();
    let settings = json!({"options": {"height": 2.0}, "machine": true});
    apply(&c, &request(&file, "mech", &settings)).unwrap();
    let new = props(root);
    assert_eq!(new[..old.len()], old[..], "原有场景物件的编号不能变");
    let parts = &new[old.len()..];
    assert!(
        parts.len() > 5 && parts.iter().all(|p| p.starts_with("spr_mech")),
        "{parts:?}"
    );
    let card = fs::read_to_string(root.join("lua/machines/mech.lua")).unwrap();
    assert!(parts.iter().all(|p| card.contains(&format!("\"{p}\""))));
    // 每个零件有自己的碰撞体
    let bytes = fs::read(root.join("Resource/mech.brf")).unwrap();
    assert!(bytes.windows(4).any(|w| w == b"body"));
}

#[test]
fn fbx_models_keep_their_skin_in_place() {
    let Some(file) = model("SambaDancing.fbx") else {
        return;
    };
    let (dir, c) = empty();
    let settings = json!({"options": {"height": HEIGHT}});
    let plan = json!(apply(&c, &request(&file, "dancer", &settings)).unwrap());
    let report = &plan["report"];
    assert!((report["size"][2].as_f64().unwrap() - HEIGHT).abs() < 0.001);
    let clip = report["clips"]
        .as_array()
        .unwrap()
        .iter()
        .max_by(|a, b| a["frames"].as_u64().cmp(&b["frames"].as_u64()))
        .unwrap();
    assert!(clip["error_cm"].as_f64().unwrap() < 1., "{clip}");
    // 播放中没有顶点飞出去
    let c = Catalog::open(dir.path(), None).unwrap();
    let rig = Rig::open(&c, "dancer");
    let id = c
        .animations
        .iter()
        .position(|a| a.record.bones > 1)
        .unwrap();
    let data = c.clip(id).unwrap();
    for frame in (0..data.translation.len()).step_by(50) {
        let turns: Vec<_> = data
            .rotations
            .iter()
            .map(|t| DQuat::from_array(t[frame].1.map(f64::from)))
            .collect();
        let shift = DVec3::from_array(data.translation[frame].1.map(f64::from));
        let (_, spread, _, low, high) = summary(&rig.pose(&turns, shift));
        assert!(
            spread < 0.8 && low > -0.3 && high < 2.4,
            "第 {frame} 帧 {spread} {low} {high}"
        );
    }
}

#[test]
fn too_many_bones_are_refused_until_merging_is_allowed() {
    let Some(file) = model("mixamo.fbx") else {
        return;
    };
    let (_dir, c) = empty();
    let why = transfer(&c, &request(&file, "man", &json!({})), None)
        .err()
        .unwrap();
    assert!(format!("{why:#}").contains("64"), "{why:#}");
    let plan = transfer(
        &c,
        &request(&file, "man", &json!({"options": {"reduce": true}})),
        None,
    )
    .unwrap();
    let report = &json!(plan)["report"];
    assert!(report["bones"].as_u64().unwrap() <= 64);
    assert!(!report["merged"].as_array().unwrap().is_empty());
}

/// 头是根骨骼时站在 0 号，上级指向自己的骨架会让引擎出错。
#[test]
fn a_root_named_head_stays_the_root() {
    let (Some(file), Some(dir)) = (model("shark.glb"), writable("gekokujo")) else {
        return;
    };
    let c = Catalog::open(dir.path(), None).unwrap();
    let plan = apply(&c, &request(&file, "shark", &json!({"race": true}))).unwrap();
    assert!(
        plan.warnings.iter().any(|w| w.contains("没有认出头")),
        "{:?}",
        plan.warnings
    );
    let c = Catalog::open(dir.path(), None).unwrap();
    assert_eq!(bones(&c, "shark")[0], "Head.5");
    let rig = Rig::open(&c, "shark");
    let parents: Vec<i32> = rig.bones.iter().map(|b| b.0).collect();
    assert_eq!(parents[0], -1);
    for (bone, parent) in parents.iter().enumerate().skip(1) {
        assert!(
            (0..bone as i32).contains(parent),
            "{bone} 的上级是 {parent}"
        );
    }
}

/// 装有 limits 插件的游戏能用 255 根骨骼，全部留下时动作和原模型一样。
#[test]
fn a_raised_limit_keeps_every_bone() {
    let Some(file) = model("Bee.glb") else {
        return;
    };
    for race in [false, true] {
        let plan = compare(&file, &facts("Bee"), &json!({"max_bones": 255}), race, 0.);
        if plan.is_null() {
            return;
        }
        let report = &plan["report"];
        // 文件里有 107 个关节，多出的是不带动皮肤的控制骨骼
        assert!(report["bones"].as_u64() > Some(64), "{report}");
        assert_eq!(report["merged"], json!([]));
        let warnings = plan["warnings"].to_string();
        assert!(warnings.contains("limits 插件"), "{warnings}");
    }
    let (_dir, c) = empty();
    for limit in [31, 256] {
        let settings = json!({"options": {"max_bones": limit}});
        let why = transfer(&c, &request(&file, "bee", &settings), None);
        assert!(why.is_err(), "接受了上限 {limit}");
    }
}

/// 公开模型的内容，改写后另存成 glTF。
struct Source {
    json: Value,
    data: Vec<u8>,
}

impl Source {
    fn open(file: &Path) -> Self {
        let bytes = fs::read(file).unwrap();
        let size = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        let split = 20 + size(12);
        Self {
            json: serde_json::from_slice(&bytes[20..split]).unwrap(),
            data: bytes[split + 8..split + 8 + size(split)].to_vec(),
        }
    }

    /// 用小数保存的访问器，每行 N 个。
    fn floats<const N: usize>(&self, accessor: &Value) -> Vec<[f64; N]> {
        let accessor = &self.json["accessors"][accessor.as_u64().unwrap() as usize];
        let view = &self.json["bufferViews"][accessor["bufferView"].as_u64().unwrap() as usize];
        assert_eq!(accessor["componentType"], 5126);
        let number = |v: &Value| v.as_u64().unwrap_or(0) as usize;
        let start = number(&accessor["byteOffset"]) + number(&view["byteOffset"]);
        let step = view["byteStride"].as_u64().map_or(N * 4, |s| s as usize);
        let value = |at: usize| f32::from_le_bytes(self.data[at..at + 4].try_into().unwrap());
        (0..number(&accessor["count"]))
            .map(|i| std::array::from_fn(|k| f64::from(value(start + i * step + k * 4))))
            .collect()
    }

    fn view(&mut self, bytes: &[u8], step: Option<usize>) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let mut view =
            json!({"buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len()});
        if let Some(step) = step {
            view["byteStride"] = json!(step);
        }
        self.data.extend(bytes);
        let views = self.json["bufferViews"].as_array_mut().unwrap();
        views.push(view);
        views.len() - 1
    }

    fn accessor(&mut self, accessor: Value) -> Value {
        let accessors = self.json["accessors"].as_array_mut().unwrap();
        accessors.push(accessor);
        json!(accessors.len() - 1)
    }

    /// 把每行 N 个整数存成一列，按规范对齐到 4 字节。
    fn integers<const N: usize>(&mut self, kind: Kind, rows: &[[f64; N]]) -> Value {
        let step = (N * kind.size).next_multiple_of(4);
        let mut bytes = vec![];
        for row in rows {
            let start = bytes.len();
            for value in row {
                let whole = value.round() as i32;
                bytes.extend(&whole.to_le_bytes()[..kind.size]);
            }
            bytes.resize(start + step, 0);
        }
        let ends = |pick: fn(f64, f64) -> f64| -> Vec<f64> {
            let column = |k: usize| rows.iter().map(move |r| r[k].round());
            (0..N).map(|k| column(k).reduce(pick).unwrap()).collect()
        };
        let view = self.view(&bytes, Some(step));
        self.accessor(json!({
            "bufferView": view, "componentType": kind.code, "normalized": kind.normalized,
            "count": rows.len(), "type": format!("VEC{N}"), "min": ends(f64::min), "max": ends(f64::max)
        }))
    }

    fn save(mut self, name: &str) -> (tempfile::TempDir, PathBuf) {
        self.json["buffers"][0] = json!({"uri": "data.bin", "byteLength": self.data.len()});
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("data.bin"), &self.data).unwrap();
        let file = dir.path().join(format!("{name}.gltf"));
        fs::write(&file, self.json.to_string()).unwrap();
        (dir, file)
    }
}

/// KHR_mesh_quantization 允许的一种整数。
#[derive(Clone, Copy)]
struct Kind {
    code: u32,
    size: usize,
    signed: bool,
    normalized: bool,
}

impl Kind {
    fn all() -> impl Iterator<Item = Self> {
        let kinds = [
            (5120, 1, true),
            (5121, 1, false),
            (5122, 2, true),
            (5123, 2, false),
        ];
        kinds.into_iter().flat_map(|(code, size, signed)| {
            [false, true].map(|normalized| Self {
                code,
                size,
                signed,
                normalized,
            })
        })
    }

    /// 能表示的最大整数。
    fn most(self) -> f64 {
        f64::from((1u32 << (self.size * 8 - usize::from(self.signed))) - 1)
    }

    /// 把一组数值铺满整数的范围，返回整数，和读取方要乘的倍率与要加的偏移。
    fn fill<const N: usize>(self, rows: &[[f64; N]]) -> (Vec<[f64; N]>, f64, [f64; N]) {
        let end =
            |k: usize, pick: fn(f64, f64) -> f64| rows.iter().map(|r| r[k]).reduce(pick).unwrap();
        let low: [f64; N] = std::array::from_fn(|k| end(k, f64::min));
        let high: [f64; N] = std::array::from_fn(|k| end(k, f64::max));
        let widest = (0..N).map(|k| high[k] - low[k]).fold(0., f64::max);
        // 有符号的从 -1 到 1，无符号的从 0 到 1
        let (unit, shift) = if self.signed {
            (
                widest / 2.,
                std::array::from_fn(|k| (low[k] + high[k]) / 2.),
            )
        } else {
            (widest, low)
        };
        let whole = |r: &[f64; N]| std::array::from_fn(|k| (r[k] - shift[k]) / unit * self.most());
        let scale = if self.normalized {
            unit
        } else {
            unit / self.most()
        };
        (rows.iter().map(whole).collect(), scale, shift)
    }
}

/// 位置的整数由蒙皮矩阵还原，贴图坐标的由 KHR_texture_transform 还原，写法与 gltfpack 相同。
#[test]
fn skinned_vertices_can_be_stored_as_integers() {
    let Some(file) = model("CesiumMan.glb") else {
        return;
    };
    for kind in Kind::all() {
        let mut g = Source::open(&file);
        let old = g.json["meshes"][0]["primitives"][0]["attributes"].clone();
        let (rows, scale, shift) = kind.fill(&g.floats::<3>(&old["POSITION"]));
        let position = g.integers(kind, &rows);
        let restore = DMat4::from_translation(DVec3::from_array(shift))
            * DMat4::from_scale(DVec3::splat(scale));
        let inverse = g.floats::<16>(&g.json["skins"][0]["inverseBindMatrices"].clone());
        let changed = inverse.iter().map(|m| DMat4::from_cols_array(m) * restore);
        let bytes: Vec<u8> = changed
            .flat_map(|m| m.as_mat4().to_cols_array())
            .flat_map(f32::to_le_bytes)
            .collect();
        let view = g.view(&bytes, None);
        let matrices = json!({"bufferView": view, "componentType": 5126, "count": inverse.len(), "type": "MAT4"});
        g.json["skins"][0]["inverseBindMatrices"] = g.accessor(matrices);

        let (rows, scale, shift) = kind.fill(&g.floats::<2>(&old["TEXCOORD_0"]));
        let uv = g.integers(kind, &rows);
        let change = json!({"scale": [scale, scale], "offset": shift});
        let texture = &mut g.json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"];
        texture["extensions"] = json!({"KHR_texture_transform": change});

        // 法线只能是有符号的，权重只能是无符号的，都要 normalized
        let like = |signed: bool| {
            let mut all = Kind::all().filter(|k| k.normalized && k.size == kind.size);
            all.find(|k| k.signed == signed).unwrap()
        };
        let (small, unsigned) = (like(true), like(false));
        let normals = g.floats::<3>(&old["NORMAL"]);
        let normals: Vec<_> = normals
            .iter()
            .map(|n| n.map(|v| v * small.most()))
            .collect();
        let normals = g.integers(small, &normals);
        let weights = g.floats::<4>(&old["WEIGHTS_0"]);
        let weights: Vec<_> = weights
            .iter()
            .map(|w| w.map(|v| v * unsigned.most()))
            .collect();
        let weights = g.integers(unsigned, &weights);

        let new = &mut g.json["meshes"][0]["primitives"][0]["attributes"];
        (new["POSITION"], new["TEXCOORD_0"]) = (position, uv);
        (new["NORMAL"], new["WEIGHTS_0"]) = (normals, weights);
        g.json["extensionsUsed"] = json!(["KHR_mesh_quantization", "KHR_texture_transform"]);
        g.json["extensionsRequired"] = json!(["KHR_mesh_quantization", "KHR_texture_transform"]);
        let (_folder, file) = g.save(&format!("{}-{}", kind.code, kind.normalized));
        // 8 位整数的一格是身高的 1/255
        let rough = if kind.size == 1 { HEIGHT / 255. } else { 0. };
        compare(&file, &facts("CesiumMan"), &json!({}), false, rough);
    }
}

/// 没有蒙皮的零件由节点的缩放还原，形变和位置用同一个倍率。
#[test]
fn morphs_can_be_stored_as_integers() {
    let Some(file) = model("RobotExpressive.glb") else {
        return;
    };
    for kind in Kind::all().filter(|k| k.signed && k.size == 2) {
        let mut g = Source::open(&file);
        let nodes = g.json["nodes"].as_array().unwrap();
        let node = nodes
            .iter()
            .position(|n| n["name"] == "Head" && !n["mesh"].is_null());
        let node = node.unwrap();
        let mesh = g.json["nodes"][node]["mesh"].as_u64().unwrap() as usize;
        let parts = g.json["meshes"][mesh]["primitives"]
            .as_array()
            .unwrap()
            .clone();
        let points: Vec<_> = parts
            .iter()
            .map(|p| g.floats::<3>(&p["attributes"]["POSITION"]))
            .collect();
        let (rows, scale, shift) = kind.fill(&points.concat());
        let mut rows = rows.as_slice();
        for (part, points) in parts.iter().zip(&points) {
            let (own, rest) = rows.split_at(points.len());
            rows = rest;
            let position = g.integers(kind, own);
            let mut targets = vec![];
            for target in part["targets"].as_array().unwrap() {
                let steps = if kind.normalized { kind.most() } else { 1. };
                let moves = g.floats::<3>(&target["POSITION"]);
                let moves: Vec<_> = moves.iter().map(|m| m.map(|v| v / scale * steps)).collect();
                targets.push(json!({"POSITION": g.integers(kind, &moves)}));
            }
            let index = parts.iter().position(|p| p == part).unwrap();
            let new = &mut g.json["meshes"][mesh]["primitives"][index];
            new["attributes"]["POSITION"] = position;
            new["targets"] = json!(targets);
        }
        // 多加一个节点放还原用的变换，原来的节点照常播放动画
        let all = g.json["nodes"].as_array_mut().unwrap();
        let leaf = all.len();
        all.push(json!({"mesh": mesh, "scale": [scale, scale, scale], "translation": shift}));
        let own = all[node].as_object_mut().unwrap();
        own.remove("mesh");
        let children = own.entry("children").or_insert(json!([]));
        children.as_array_mut().unwrap().push(json!(leaf));
        g.json["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
        let (_folder, file) = g.save(&format!("morph-{}", kind.normalized));
        compare(&file, &facts("RobotExpressive"), &json!({}), false, 0.);
    }
}

/// 平移、转动、不等比缩放和另一组贴图坐标同时写在扩展里。
#[test]
fn a_moved_texture_keeps_its_place_on_the_model() {
    let Some(file) = model("CesiumMan.glb") else {
        return;
    };
    let mut facts = facts("CesiumMan");
    let moved = facts["moved"].take();
    facts["corners"] = moved["corners"].clone();
    let mut g = Source::open(&file);
    let own = g.json["meshes"][0]["primitives"][0]["attributes"].as_object_mut();
    let own = own.unwrap();
    let uv = own.remove("TEXCOORD_0").unwrap();
    own.insert("TEXCOORD_1".into(), uv);
    let texture = &mut g.json["materials"][0]["pbrMetallicRoughness"]["baseColorTexture"];
    texture["extensions"] = json!({"KHR_texture_transform": {
        "offset": moved["offset"], "rotation": moved["rotation"], "scale": moved["scale"], "texCoord": 1
    }});
    g.json["extensionsRequired"] = json!(["KHR_texture_transform"]);
    let (_folder, file) = g.save("moved");
    compare(&file, &facts, &json!({}), false, 0.);
}

/// 一根两节的棍子。change 在写出前改动 glTF 的内容。
fn stick(change: impl Fn(&mut Value)) -> tempfile::TempDir {
    let mut bytes: Vec<u8> = vec![];
    let mut floats = |values: &[f32]| bytes.extend(values.iter().flat_map(|v| v.to_le_bytes()));
    floats(&[
        -0.1, 0., 0., 0.1, 0., 0., 0., 1., 0., -0.1, 1., 0., 0.1, 1., 0., 0., 2., 0.,
    ]);
    let identity = [
        1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.,
    ];
    floats(&identity);
    let mut up = identity;
    up[13] = -1.;
    floats(&up);
    for bone in [0., 0., 0., 1., 1., 1.] {
        floats(&[1. - bone, bone, 0., 0.]);
    }
    bytes.extend([0u8, 1, 0, 0].repeat(6));
    let mut gltf = json!({
        "asset": {"version": "2.0"},
        "buffers": [{"uri": "stick.bin", "byteLength": bytes.len()}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": 72},
            {"buffer": 0, "byteOffset": 72, "byteLength": 128},
            {"buffer": 0, "byteOffset": 200, "byteLength": 96},
            {"buffer": 0, "byteOffset": 296, "byteLength": 24}
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": 6, "type": "VEC3", "min": [-0.1, 0, 0], "max": [0.1, 2, 0]},
            {"bufferView": 1, "componentType": 5126, "count": 2, "type": "MAT4"},
            {"bufferView": 2, "componentType": 5126, "count": 6, "type": "VEC4"},
            {"bufferView": 3, "componentType": 5121, "count": 6, "type": "VEC4"}
        ],
        "materials": [{"name": "wood"}],
        "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "WEIGHTS_0": 2, "JOINTS_0": 3}, "material": 0}]}],
        "skins": [{"joints": [1, 2], "inverseBindMatrices": 1}],
        "nodes": [{"mesh": 0, "skin": 0}, {"name": "lower", "children": [2]}, {"name": "upper", "translation": [0, 1, 0]}],
        "scenes": [{"nodes": [0, 1]}], "scene": 0
    });
    change(&mut gltf);
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("stick.bin"), &bytes).unwrap();
    fs::write(dir.path().join("stick.gltf"), gltf.to_string()).unwrap();
    dir
}

#[test]
fn files_outside_the_model_folder_are_never_read() {
    let (_dir, c) = empty();
    let plain = stick(|_| ());
    assert!(
        transfer(
            &c,
            &request(&plain.path().join("stick.gltf"), "stick", &json!({})),
            None
        )
        .is_ok()
    );
    let secret = tempfile::tempdir().unwrap();
    let outside = secret.path().join("other.bin");
    fs::copy(plain.path().join("stick.bin"), &outside).unwrap();
    let up = format!(
        "../{}/other.bin",
        secret.path().file_name().unwrap().to_string_lossy()
    );
    for uri in [outside.to_string_lossy().into_owned(), up] {
        let model = stick(|g| g["buffers"][0]["uri"] = json!(uri));
        let result = transfer(
            &c,
            &request(&model.path().join("stick.gltf"), "stick", &json!({})),
            None,
        );
        assert!(result.is_err(), "读了模型文件夹以外的 {uri}");
    }
}

#[test]
fn broken_models_are_refused() {
    let (_dir, c) = empty();
    type Change = fn(&mut Value);
    let cases: [(&str, Change); 6] = [
        ("互为父子的节点", |g| {
            g["nodes"][2]["children"] = json!([1])
        }),
        ("超出数据的访问器", |g| {
            g["accessors"][0]["count"] = json!(60000)
        }),
        ("不存在的关节", |g| {
            g["skins"][0]["joints"] = json!([1, 9])
        }),
        ("没有模型", |g| g["nodes"][0] = json!({"name": "empty"})),
        ("比顶点少的法线", |g| {
            let position = g["meshes"][0]["primitives"][0]["attributes"]["POSITION"].clone();
            let mut short = g["accessors"][position.as_u64().unwrap() as usize].clone();
            short["count"] = json!(1);
            let all = g["accessors"].as_array_mut().unwrap();
            all.push(short);
            let last = json!(all.len() - 1);
            g["meshes"][0]["primitives"][0]["attributes"]["NORMAL"] = last;
        }),
        ("只有长度的稀疏数据", |g| {
            let accessor = &mut g["accessors"][0];
            accessor["count"] = json!(4_000_000_000_u32);
            accessor.as_object_mut().unwrap().remove("bufferView");
        }),
    ];
    for (what, change) in cases {
        let model = stick(change);
        let result = transfer(
            &c,
            &request(&model.path().join("stick.gltf"), "stick", &json!({})),
            None,
        );
        assert!(result.is_err(), "接受了{what}");
    }
}

/// 稀疏数据只写长度，再被重复引用，几千字节的文件能展开到几百 GB。
#[test]
fn small_files_that_unpack_to_gigabytes_are_refused() {
    let (_dir, c) = empty();
    let sparse = |kind: &str| {
        json!({
            "componentType": 5126, "count": 9_000_000, "type": kind, "min": [-1, 0, 0], "max": [1, 2, 0],
            "sparse": {
                "count": 1,
                "indices": {"bufferView": 3, "componentType": 5121},
                "values": {"bufferView": 0}
            }
        })
    };
    let nodes = stick(|g| {
        g["accessors"][0] = sparse("VEC3");
        let nodes = g["nodes"].as_array_mut().unwrap();
        nodes.extend((0..200).map(|_| json!({"mesh": 0, "skin": 0})));
    });
    let shapes = stick(|g| {
        g["accessors"][0] = sparse("VEC3");
        g["meshes"][0]["primitives"][0]["targets"] = json!(vec![json!({"POSITION": 0}); 200]);
    });
    let channels = stick(|g| {
        let all = g["accessors"].as_array_mut().unwrap();
        all.extend([sparse("SCALAR"), sparse("VEC3")]);
        let channel = json!({"sampler": 0, "target": {"node": 1, "path": "translation"}});
        g["animations"] = json!([{
            "samplers": [{"input": 4, "output": 5}], "channels": vec![channel; 200]
        }]);
    });
    let names = stick(|g| {
        g["meshes"][0]["extras"] = json!({"targetNames": ["x".repeat(100_000)]});
        let nodes = g["nodes"].as_array_mut().unwrap();
        nodes.extend((0..30_000).map(|_| json!({"mesh": 0, "skin": 0})));
    });
    for model in [nodes, shapes, channels, names] {
        let result = transfer(
            &c,
            &request(&model.path().join("stick.gltf"), "stick", &json!({})),
            None,
        );
        let error = format!("{:#}", result.err().unwrap());
        assert!(error.contains("展开后过大"), "{error}");
    }
}

/// 两只狐狸并进同一个蒙皮，第二只由节点缩小并移开，顶点和蒙皮矩阵仍是原来的单位。
/// 把几个模型拼到一副骨架上的文件就是这样。
fn two_foxes(file: &Path, scale: f32) -> tempfile::TempDir {
    let bytes = fs::read(file).unwrap();
    let size = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
    let split = 20 + size(12);
    let mut g: Value = serde_json::from_slice(&bytes[20..split]).unwrap();
    let mut data = bytes[split + 8..split + 8 + size(split)].to_vec();
    let index = |v: &Value| v.as_u64().unwrap() as usize;
    // 紧密排列的内容，每个元素 length 字节
    let packed = |g: &Value, accessor: usize, length: usize| -> Vec<u8> {
        let accessor = &g["accessors"][accessor];
        let view = &g["bufferViews"][index(&accessor["bufferView"])];
        let start = [accessor, view].map(|v| v["byteOffset"].as_u64().unwrap_or(0) as usize);
        let from = split + 8 + start[0] + start[1];
        let stride = view["byteStride"].as_u64().map_or(length, |s| s as usize);
        let each = (0..index(&accessor["count"])).map(|i| from + i * stride);
        each.flat_map(|at| bytes[at..at + length].to_vec())
            .collect()
    };
    let mut append = |g: &mut Value, like: usize, count: usize, new: &[u8]| {
        data.resize(data.len().next_multiple_of(4), 0);
        let views = g["bufferViews"].as_array_mut().unwrap();
        views.push(json!({"buffer": 0, "byteOffset": data.len(), "byteLength": new.len()}));
        let view = views.len() - 1;
        data.extend(new);
        let kind = &g["accessors"][like];
        let accessor = json!({
            "bufferView": view, "count": count, "type": kind["type"], "componentType": kind["componentType"]
        });
        let accessors = g["accessors"].as_array_mut().unwrap();
        accessors.push(accessor);
        accessors.len() - 1
    };

    let nodes = g["nodes"].as_array().unwrap().clone();
    let first = nodes.len();
    let bones = g["skins"][0]["joints"].as_array().unwrap().clone();
    let inverse = index(&g["skins"][0]["inverseBindMatrices"]);
    let both = packed(&g, inverse, 64).repeat(2);
    g["skins"][0]["inverseBindMatrices"] = json!(append(&mut g, inverse, bones.len() * 2, &both));
    let moved = bones.iter().map(|b| json!(index(b) + first));
    g["skins"][0]["joints"]
        .as_array_mut()
        .unwrap()
        .extend(moved);

    let mut mesh = g["meshes"][0].clone();
    let joints = index(&mesh["primitives"][0]["attributes"]["JOINTS_0"]);
    assert_eq!(g["accessors"][joints]["componentType"], 5123);
    let old = packed(&g, joints, 8);
    let count = old.len() / 8;
    let shifted = old.as_chunks::<2>().0.iter();
    let shifted: Vec<u8> = shifted
        .flat_map(|n| (u16::from_le_bytes(*n) + bones.len() as u16).to_le_bytes())
        .collect();
    mesh["primitives"][0]["attributes"]["JOINTS_0"] =
        json!(append(&mut g, joints, count, &shifted));
    g["meshes"].as_array_mut().unwrap().push(mesh);

    let all = g["nodes"].as_array_mut().unwrap();
    for mut node in nodes {
        for child in node["children"].as_array_mut().into_iter().flatten() {
            *child = json!(index(child) + first);
        }
        if !node["mesh"].is_null() {
            node["mesh"] = json!(1);
        }
        all.push(node);
    }
    all.push(json!({"name": "small", "scale": vec![scale; 3], "translation": [100, 0, 0], "children": [first]}));
    let top = json!([0, 1, first + 1, first * 2]);
    g["scenes"][0]["nodes"] = top;
    g["buffers"][0] = json!({"uri": "foxes.bin", "byteLength": data.len()});
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("foxes.bin"), data).unwrap();
    fs::write(dir.path().join("foxes.gltf"), g.to_string()).unwrap();
    dir
}

#[test]
fn parts_with_their_own_unit_keep_their_size() {
    let Some(file) = model("Fox.glb") else {
        return;
    };
    let import = |file: &Path| {
        let (dir, c) = empty();
        apply(
            &c,
            &request(file, "fox", &json!({"options": {"scale": 0.01}})),
        )
        .unwrap();
        let c = Catalog::open(dir.path(), None).unwrap();
        summary(&Rig::open(&c, "fox").pose(&[], DVec3::ZERO))
    };
    let one = import(&file);
    for scale in [0.25, 0.01] {
        let foxes = two_foxes(&file, scale);
        let two = import(&foxes.path().join("foxes.gltf"));
        let expected = one.0 * (1. + f64::from(scale).powi(2));
        assert!(
            (two.0 / expected - 1.).abs() < 1e-3,
            "{scale}：{} {expected}",
            two.0
        );
        assert!(
            (two.4 - one.4).abs() < 1e-3,
            "{scale}：高度 {} {}",
            two.4,
            one.4
        );
    }
}

/// 名称来自模型文件，写进 Lua 和 XML 时不能变成代码。
#[test]
fn names_from_the_model_cannot_escape_into_scripts() {
    let Some(dir) = writable("gekokujo") else {
        return;
    };
    let model = stick(|g| {
        g["nodes"][1]["name"] = json!("a\"] = 1, x = os.exit(), [\"b");
        g["nodes"][2]["name"] = json!("</Skeleton><evil/>]]\n--");
    });
    let c = Catalog::open(dir.path(), None).unwrap();
    apply(
        &c,
        &request(
            &model.path().join("stick.gltf"),
            "stick",
            &json!({"race": true}),
        ),
    )
    .unwrap();
    let card = fs::read_to_string(dir.path().join("lua/creatures/stick.lua")).unwrap();
    assert!(
        !card.contains("\"a\"] = 1") && card.lines().all(|l| !l.trim_start().starts_with("--\"")),
        "{card}"
    );
    let bodies = fs::read_to_string(dir.path().join("Data/skeleton_bodies.xml")).unwrap();
    assert!(!bodies.contains("<evil/>"), "{bodies}");
}

/// 每张底色贴图缩到 4×4 的平均颜色。
fn colours(c: &Catalog) -> Vec<Vec<f64>> {
    let mut out = vec![];
    for (id, _) in c.meshes.iter().enumerate() {
        for map in c.trace(id).unwrap().materials.iter().flat_map(|m| &m.maps) {
            if map.file.is_none() {
                continue;
            }
            let data = c.texture(id, map.name).unwrap();
            let side =
                |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            let (width, height) = (side(0), side(4));
            let mut sums = [0u64; 48];
            for (i, pixel) in data[8..].as_chunks::<4>().0.iter().enumerate() {
                let cell = i / width * 4 / height * 4 + i % width * 4 / width;
                for k in 0..3 {
                    sums[cell * 3 + k] += u64::from(pixel[k]);
                }
            }
            let each = (width * height / 16) as f64;
            out.push(sums.iter().map(|s| *s as f64 / each).collect());
        }
    }
    out
}

fn close(found: &[f64], want: &Value) -> bool {
    let want = want.as_array().unwrap().iter();
    want.zip(found)
        .all(|(want, found)| (want.as_f64().unwrap() - found).abs() < 4.)
}

/// PNG 和 JPEG 贴图转成 DDS 后颜色不变，参照值由 Pillow 算出。鲨鱼和蜜蜂的贴图写在旧式材质扩展里。
#[test]
fn textures_keep_their_colours() {
    for name in ["Fox", "CesiumMan", "Soldier", "shark", "Bee"] {
        let Some(file) = model(&format!("{name}.glb")) else {
            return;
        };
        let (dir, c) = empty();
        let settings = json!({"options": {"reduce": true}});
        apply(&c, &request(&file, "it", &settings)).unwrap();
        let c = Catalog::open(dir.path(), None).unwrap();
        let facts = facts(name);
        let wanted = facts["pictures"].as_object().unwrap();
        assert!(!wanted.is_empty());
        let found = colours(&c);
        assert!(!found.is_empty(), "{name} 没有带上贴图");
        for found in found {
            assert!(
                wanted.values().any(|want| close(&found, want)),
                "{name} 的贴图颜色不对：{found:?}"
            );
        }
    }
}

/// 把 Fox 的贴图改成别的写法，返回导入结果和导入后的 MOD。
fn repainted(
    file: &Path,
    texture: &Value,
    picture: &[u8],
) -> (tempfile::TempDir, Catalog, Vec<String>) {
    let mut g = Source::open(file);
    let view = g.view(picture, None);
    let images = g.json["images"].as_array_mut().unwrap();
    assert_eq!(images.len(), 1);
    images.push(json!({"bufferView": view, "mimeType": "image/webp"}));
    g.json["textures"] = json!([texture]);
    let (_folder, file) = g.save("fox");
    let (dir, c) = empty();
    let plan = apply(&c, &request(&file, "it", &json!({}))).unwrap();
    let c = Catalog::open(dir.path(), None).unwrap();
    (dir, c, plan.warnings.into_iter().collect())
}

/// 三张真实的 WebP 图片，参照值由 Pillow 算出。
#[test]
fn webp_textures_keep_their_colours() {
    let (Some(fox), Some(camera)) = (model("Fox.glb"), model("steampunk_camera.glb")) else {
        return;
    };
    let source = Source::open(&camera);
    let images = source.json["images"].as_array().unwrap().iter();
    let webp = images.filter(|i| i["mimeType"] == "image/webp");
    let facts = facts("steampunk_camera");
    let wanted = facts["webp"].as_array().unwrap();
    let mut count = 0;
    for (image, want) in webp.zip(wanted) {
        let view = &source.json["bufferViews"][image["bufferView"].as_u64().unwrap() as usize];
        let start = view["byteOffset"].as_u64().unwrap() as usize;
        let length = view["byteLength"].as_u64().unwrap() as usize;
        let texture = json!({"extensions": {"EXT_texture_webp": {"source": 1}}});
        let picture = &source.data[start..start + length];
        let (_dir, c, _) = repainted(&fox, &texture, picture);
        let found = colours(&c);
        assert!(close(&found[0], want), "{found:?} 应为 {want}");
        count += 1;
    }
    assert_eq!(count, 3);
}

/// 只有读不了的贴图时用纯色代替并说明，同时带有 PNG 时用 PNG。
#[test]
fn a_texture_in_an_unknown_format_is_the_only_thing_left_out() {
    let Some(fox) = model("Fox.glb") else {
        return;
    };
    let packed = json!({"KHR_texture_basisu": {"source": 1}});
    let (_dir, c, warnings) = repainted(&fox, &json!({"extensions": packed}), b"KTX 20");
    assert_eq!(c.meshes.len(), 1);
    assert!(
        warnings.iter().any(|w| w.contains("KHR_texture_basisu")),
        "{warnings:?}"
    );
    let texture = json!({"source": 0, "extensions": packed});
    let (_dir, c, warnings) = repainted(&fox, &texture, b"KTX 20");
    let found = colours(&c);
    let want = facts("Fox")["pictures"].clone();
    let want = want.as_object().unwrap().values().next().unwrap();
    assert!(close(&found[0], want), "{found:?} 应为 {want}");
    assert!(
        !warnings.iter().any(|w| w.contains("贴图格式")),
        "{warnings:?}"
    );
}

fn refusal(file: &Path) -> String {
    let (_dir, c) = empty();
    let result = transfer(&c, &request(file, "it", &json!({})), None);
    format!("{:#}", result.err().expect("应当拒绝"))
}

#[test]
fn compressed_files_say_what_to_do() {
    let (draco, meshopt) = ("KHR_draco_mesh_compression", "EXT_meshopt_compression");
    if let Some(file) = model("YetiSmall.glb") {
        let why = refusal(&file);
        assert!(
            why.contains("Draco") && why.contains("Blender 里") && !why.contains("accessors"),
            "{why}"
        );
    }
    for (names, wanted) in [
        (vec![draco], ["Draco 压缩", "Blender 里"]),
        (vec![meshopt], ["meshopt 压缩", "Blender 5.2"]),
        (
            vec!["KHR_mesh_quantization", meshopt, "KHR_texture_basisu"],
            ["meshopt、Basis Universal 压缩", "Blender 5.3"],
        ),
        (vec!["EXT_other"], ["扩展 EXT_other", "Blender 里"]),
    ] {
        let model = stick(|g| g["extensionsRequired"] = json!(names));
        let why = refusal(&model.path().join("stick.gltf"));
        assert!(wanted.iter().all(|w| why.contains(w)), "{why}");
    }
    // 没有写成必需，数据却只有压缩的一份
    let model = stick(|g| {
        g["extensionsUsed"] = json!([draco]);
        g["accessors"][0]
            .as_object_mut()
            .unwrap()
            .remove("bufferView");
    });
    let why = refusal(&model.path().join("stick.gltf"));
    assert!(why.contains("Draco 压缩"), "{why}");
}

/// 加一段只改变形变的动画。
fn morphing(g: &mut Value) {
    let all = g["accessors"].as_array_mut().unwrap();
    for _ in 0..2 {
        all.push(
            json!({"bufferView": 0, "byteOffset": 24, "componentType": 5126, "count": 2,
            "type": "SCALAR", "min": [0], "max": [1]}),
        );
    }
    g["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION": 0}]);
    g["animations"] = json!([{"name": "gallop", "samplers": [{"input": 4, "output": 5}],
        "channels": [{"sampler": 0, "target": {"node": 0, "path": "weights"}}]}]);
}

#[test]
fn animations_that_only_change_morphs_are_explained() {
    let model = stick(|g| {
        morphing(g);
        g["nodes"][0] = json!({"mesh": 0});
        g["skins"] = json!([]);
    });
    let why = refusal(&model.path().join("stick.gltf"));
    assert!(
        why.contains("gallop") && why.contains("只改变形变") && why.contains("骨架"),
        "{why}"
    );
    // 有骨架时只丢下这段动画
    let model = stick(morphing);
    let (_dir, c) = empty();
    let file = model.path().join("stick.gltf");
    let plan = transfer(&c, &request(&file, "stick", &json!({})), None).unwrap();
    assert!(
        plan.warnings.iter().any(|w| w.contains("gallop")),
        "{:?}",
        plan.warnings
    );
    assert!(!plan.mapping.iter().any(|m| m["kind"] == "animation"));
}

/// 数值和种类写错的文件只能报错，不能让程序退出。
#[test]
fn damaged_numbers_never_stop_the_program() {
    let (_dir, c) = empty();
    let base = |g: &mut Value| {
        morphing(g);
        let all = g["accessors"].as_array_mut().unwrap();
        for (kind, count) in [("VEC2", 6), ("VEC4", 2)] {
            all.push(
                json!({"bufferView": 2, "byteOffset": 0, "componentType": 5122, "count": count,
                "type": kind, "normalized": true, "sparse": {"count": 1,
                "indices": {"bufferView": 3, "byteOffset": 1, "componentType": 5121},
                "values": {"bufferView": 2, "byteOffset": 0}}}),
            );
        }
        g["meshes"][0]["primitives"][0]["attributes"]["TEXCOORD_0"] = json!(6);
        let clip = &mut g["animations"][0];
        let samplers = clip["samplers"].as_array_mut().unwrap();
        samplers.push(json!({"input": 4, "output": 7}));
        let channels = clip["channels"].as_array_mut().unwrap();
        channels.push(json!({"sampler": 1, "target": {"node": 2, "path": "rotation"}}));
        g["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
    };
    let good = stick(base);
    let file = good.path().join("stick.gltf");
    transfer(&c, &request(&file, "stick", &json!({})), None).unwrap();
    let text = fs::read_to_string(&file).unwrap();
    let whole: Value = serde_json::from_str(&text).unwrap();
    let huge = json!(u64::MAX);
    let values = [
        json!(0),
        json!(1),
        json!(7),
        json!(4096),
        json!(u32::MAX),
        huge,
    ];
    let kinds = [5120, 5121, 5122, 5123, 5125, 5126].map(|k| json!(k));
    let types = ["SCALAR", "VEC2", "VEC3", "VEC4", "MAT4"].map(|k| json!(k));
    let mut places = vec![];
    for (i, _) in whole["accessors"].as_array().unwrap().iter().enumerate() {
        let at = format!("/accessors/{i}");
        places.push((at.clone(), "componentType", kinds.as_slice()));
        places.push((at.clone(), "type", &types));
        for key in ["count", "byteOffset", "bufferView"] {
            places.push((at.clone(), key, &values));
        }
        for part in ["indices", "values"] {
            let at = format!("{at}/sparse/{part}");
            places.push((at.clone(), "componentType", &kinds));
            places.push((at.clone(), "byteOffset", &values));
            places.push((at, "bufferView", &values));
        }
        places.push((format!("{at}/sparse"), "count", &values));
    }
    for (i, _) in whole["bufferViews"].as_array().unwrap().iter().enumerate() {
        for key in ["byteOffset", "byteLength", "byteStride"] {
            places.push((format!("/bufferViews/{i}"), key, &values));
        }
    }
    let mut tried = 0;
    for (place, key, values) in places {
        for value in values {
            let mut changed = whole.clone();
            let Some(object) = changed.pointer_mut(&place) else {
                continue;
            };
            object[key] = value.clone();
            fs::write(&file, changed.to_string()).unwrap();
            // 有的改动仍然是有效的文件，这里只要求程序照常返回
            let _ = transfer(&c, &request(&file, "stick", &json!({})), None);
            tried += 1;
        }
    }
    assert!(tried > 200, "{tried}");
}
