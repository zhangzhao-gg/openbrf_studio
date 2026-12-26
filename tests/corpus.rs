/*
 * [INPUT]: scripts/corpus.sh 下载的真实 MOD，tests/facts 中由独立实现得出的事实
 * [OUTPUT]: 几何、动作、贴图、写回、迁移、损坏文件和常驻服务的断言
 * [POS]: 真实语料上的端到端测试
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
//! 缺少语料时跳过对应 MOD。设置 `OPENBRF_CORPUS_REQUIRED=名称` 后，缺少该语料即失败。
use openbrf_studio::{
    Catalog, resources,
    transfer::{Request, transfer},
    warband::Selection,
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const NAMES: [&str; 7] = [
    "gekokujo",
    "undead-calradia",
    "pendor",
    "1866",
    "swconquest",
    "persistent-kingdoms",
    "tld",
];

fn corpus(name: &str) -> Option<PathBuf> {
    let root = env::var_os("OPENBRF_CORPUS").map_or_else(
        || Path::new(env!("CARGO_MANIFEST_DIR")).join(".local/corpus"),
        PathBuf::from,
    );
    let path = root.join(name);
    if path.join("module.ini").is_file() {
        return Some(path);
    }
    let required = env::var("OPENBRF_CORPUS_REQUIRED").unwrap_or_default();
    assert!(
        !required.split(',').any(|n| n == name),
        "缺少语料 {name}，先运行 scripts/corpus.sh {name}"
    );
    eprintln!("跳过 {name}，运行 scripts/corpus.sh {name} 后再测");
    None
}

fn available() -> Vec<(&'static str, PathBuf)> {
    NAMES
        .into_iter()
        .filter_map(|n| Some((n, corpus(n)?)))
        .collect()
}

fn facts(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/facts/{name}.json"));
    serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn hex(digest: Sha256) -> String {
    digest
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn floats(digest: &mut Sha256, values: &[f32]) {
    digest.update(
        values
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect::<Vec<_>>(),
    );
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

/// 展开后的每个网格都与独立实现一致，参照判为无效的网格也报错。
#[test]
fn geometry_and_motion_match_an_independent_reader() {
    let mut modules: Vec<_> = available()
        .into_iter()
        .map(|(name, root)| (name, "Resource/", "mod", root, None))
        .collect();
    // 本体资源只在本机有正版游戏时核对
    if let Some(game) = env::var_os("WARBAND_DIR").map(PathBuf::from) {
        let native = game.join("Modules/Native");
        modules.push(("warband-common", "", "base", native, Some(game)));
    }
    for (name, folder, origin, root, game) in modules {
        let facts = facts(name);
        let c = Catalog::open(&root, game.as_deref()).unwrap();
        let mut compared = 0;
        for (source, archive) in c.summary.archives.iter().enumerate() {
            let known = &facts["archives"][format!("{folder}{}", archive.file)];
            if archive.origin != origin || known.is_null() {
                continue;
            }
            assert_eq!(archive.error, None, "{name} {}", archive.file);
            let (mut geometry, mut invalid) = (Sha256::new(), vec![]);
            let (mut vertices, mut faces) = (0, 0);
            for (id, mesh) in c
                .meshes
                .iter()
                .enumerate()
                .filter(|(_, m)| m.source == source)
            {
                let r = &mesh.record;
                vertices += r.vertices;
                faces += r.triangles;
                let Ok(g) = c.geometry(id) else {
                    invalid.push(r.name.clone());
                    continue;
                };
                geometry.update(&r.name);
                geometry.update(&r.material);
                floats(&mut geometry, &g.positions);
                floats(&mut geometry, &g.normals);
                floats(&mut geometry, &g.uv);
                geometry.update(&g.colors);
                geometry.update(
                    g.indices
                        .iter()
                        .flat_map(|i| i.to_le_bytes())
                        .collect::<Vec<_>>(),
                );
            }
            let mut motion = Sha256::new();
            for (id, a) in c
                .animations
                .iter()
                .enumerate()
                .filter(|(_, a)| a.source == source)
            {
                let clip = c.clip(id).unwrap();
                motion.update(&a.record.name);
                for (time, value) in clip.rotations.iter().flatten() {
                    motion.update(time.to_le_bytes());
                    floats(&mut motion, value);
                }
                for (time, value) in &clip.translation {
                    motion.update(time.to_le_bytes());
                    floats(&mut motion, value);
                }
            }
            let found = json!({
                "vertices": vertices, "faces": faces, "invalid": invalid,
                "geometry": hex(geometry), "motion": hex(motion)
            });
            for key in ["vertices", "faces", "invalid", "geometry", "motion"] {
                assert_eq!(found[key], known[key], "{name} {} {key}", archive.file);
            }
            compared += 1;
        }
        assert!(compared > 0, "{name} 没有可核对的资源包");
        eprintln!("{name}：{compared} 个资源包一致");
    }
}

/// 首层像素的均值和抽样点与 Pillow 接近。两者对 565 颜色和插值的取整不同。
#[test]
fn textures_match_pillow() {
    for (name, root) in available() {
        let facts = facts(name);
        let c = Catalog::open(&root, None).unwrap();
        let mut compared = 0;
        for (id, image) in c.images.iter().enumerate() {
            let (Some(file), Some(folder)) = (&image.file, &image.folder) else {
                continue;
            };
            let known = &facts["textures"][format!("{folder}/{file}")];
            if known.is_null() || image.provider != Some("mod") || !image.frames.is_empty() {
                continue;
            }
            let info = c.image_info(id, None).unwrap();
            assert_eq!(
                json!([info.width, info.height]),
                known["size"],
                "{name} {file}"
            );
            if info.width.max(info.height) > 4096 {
                continue;
            }
            let data = c.image_pixels(id, false).unwrap();
            let pixels = &data[8..];
            let count = (pixels.len() / 4) as f64;
            for channel in 0..4 {
                let sum: u64 = pixels
                    .iter()
                    .skip(channel)
                    .step_by(4)
                    .map(|&v| u64::from(v))
                    .sum();
                let expected = known["mean"][channel].as_f64().unwrap();
                let mean = sum as f64 / count;
                assert!(
                    (mean - expected).abs() < 1.5,
                    "{name} {file} 通道 {channel}：{mean} 与 {expected}"
                );
            }
            for spot in known["spots"].as_array().unwrap() {
                let at = |i: usize| spot[i].as_i64().unwrap();
                let start = ((at(1) * i64::from(info.width) + at(0)) * 4) as usize;
                for channel in 0..4 {
                    let difference = i64::from(pixels[start + channel]) - at(2 + channel);
                    assert!(
                        difference.abs() <= 8,
                        "{name} {file} {spot} 通道 {channel} 差 {difference}"
                    );
                }
            }
            compared += 1;
        }
        eprintln!("{name}：{compared} 张贴图一致");
    }
}

/// 在真实资源包上改材质、改贴图和变换，只影响目标，回退后逐字节还原。
#[test]
fn edits_touch_one_record_and_revert_to_the_original_bytes() {
    let Some(root) = corpus("gekokujo") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    copy(&root.join("Resource"), &dir.path().join("Resource"));
    copy(&root.join("Textures"), &dir.path().join("Textures"));
    fs::copy(root.join("module.ini"), dir.path().join("module.ini")).unwrap();
    let c = Catalog::open(dir.path(), None).unwrap();
    // 每个可编辑的资源包各选一个包内唯一的网格
    let mut targets = vec![];
    for (source, archive) in c
        .summary
        .archives
        .iter()
        .enumerate()
        .filter(|(_, a)| a.editable)
    {
        let unique = c.meshes.iter().position(|m| {
            let same = |o: &&openbrf_studio::Entry<openbrf_studio::Mesh>| {
                o.source == source && o.record.name.eq_ignore_ascii_case(&m.record.name)
            };
            m.source == source
                && m.record.triangles > 0
                && c.meshes.iter().filter(same).count() == 1
        });
        targets.extend(unique.map(|id| (archive.file.clone(), id)));
    }
    assert!(targets.len() >= 5, "语料中的可编辑资源包不足");
    for (file, id) in targets {
        let path = dir.path().join("Resource").join(&file);
        let original = fs::read(&path).unwrap();
        let name = c.meshes[id].record.name.clone();
        let c = Catalog::open(dir.path(), None).unwrap();
        let before = c.geometry(id).unwrap();
        let request = |change: Value| {
            let mut request = json!({"archive": file});
            request
                .as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            serde_json::from_value(request).unwrap()
        };
        let edit = request(
            json!({"op":"transform","mesh":name,"scale":2.0,"offset":[1.0,0.0,0.0],"rotate":[0.0,0.0,0.0]}),
        );
        let plan = c.edit(&edit, None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), original, "{file} 预览不应写入");
        assert!(c.edit(&edit, Some("0")).is_err(), "错误令牌不能写入");
        c.edit(&edit, Some(&plan.token)).unwrap();

        let changed = Catalog::open(dir.path(), None).unwrap();
        assert!(c.changed());
        // 刚写完的文件会多扫描一次，过了系统时钟的一格后不再算作有变化
        let deadline = Instant::now() + Duration::from_secs(5);
        while Catalog::open(dir.path(), None).unwrap().changed() {
            assert!(
                Instant::now() < deadline,
                "{file} 没有改动，却一直要求重新扫描"
            );
        }
        let after = changed.geometry(id).unwrap();
        for (a, b) in after.positions.chunks(3).zip(before.positions.chunks(3)) {
            for (axis, offset) in [1.0, 0.0, 0.0].into_iter().enumerate() {
                assert!(
                    (a[axis] - (b[axis] * 2.0 + offset)).abs() < 1e-3,
                    "{file} {name}"
                );
            }
        }
        assert_eq!((&after.uv, &after.indices), (&before.uv, &before.indices));
        for (i, m) in c.meshes.iter().enumerate().filter(|(i, _)| *i != id) {
            if m.source == c.meshes[id].source {
                assert_eq!(
                    c.geometry(i).unwrap().positions,
                    changed.geometry(i).unwrap().positions
                );
            }
        }
        let revert = request(json!({"op": "revert"}));
        let plan = changed.edit(&revert, None).unwrap();
        changed.edit(&revert, Some(&plan.token)).unwrap();
        assert_eq!(
            sha(&fs::read(&path).unwrap()),
            sha(&original),
            "{file} 回退后应逐字节一致"
        );
    }
}

/// 把一个真实 MOD 的兵种全套装备搬进另一个 MOD，模型、材质和贴图都能在目标中解析。
#[test]
fn a_troop_moves_between_real_modules_and_undoes_cleanly() {
    let (Some(source), Some(target)) = (corpus("undead-calradia"), corpus("gekokujo")) else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    copy(&target.join("Resource"), &dir.path().join("Resource"));
    copy(&target.join("Textures"), &dir.path().join("Textures"));
    fs::copy(target.join("module.ini"), dir.path().join("module.ini")).unwrap();
    let ini = fs::read(dir.path().join("module.ini")).unwrap();
    let from = Catalog::open(&source, None).unwrap();
    let to = Catalog::open(dir.path(), None).unwrap();
    // 选模型都在来源 MOD 自身资源包里的装备
    let items: Vec<usize> = from
        .roster
        .items
        .iter()
        .filter(|it| {
            let mut parts = it.models.iter().flat_map(|m| &m.parts).peekable();
            parts.peek().is_some()
                && parts.all(|&p| from.summary.archives[from.meshes[p].source].origin == "mod")
        })
        .map(|it| it.index)
        .take(5)
        .collect();
    let troop = from
        .roster
        .troops
        .iter()
        .find(|t| t.inventory.contains(&items[0]))
        .unwrap();
    let picked: Vec<_> = items
        .iter()
        .filter(|i| troop.inventory.contains(i))
        .collect();
    let request: Request = serde_json::from_value(json!({
        "op": "full", "source": source, "archive": "moved_kit.brf", "create": true,
        "pick": {"troop": troop.index, "items": picked}
    }))
    .unwrap();
    let plan = transfer(&to, &request, None).unwrap();
    assert!(
        !dir.path().join("Resource/moved_kit.brf").exists(),
        "预览不应写入"
    );
    let plan = transfer(&to, &request, json!(plan)["token"].as_str()).unwrap();
    assert_eq!(json!(plan)["applied"], true);

    let moved = Catalog::open(dir.path(), None).unwrap();
    let archive = moved
        .summary
        .archives
        .iter()
        .position(|a| a.file == "moved_kit.brf")
        .expect("新资源包已注册");
    let mut checked = 0;
    for (id, m) in moved
        .meshes
        .iter()
        .enumerate()
        .filter(|(_, m)| m.source == archive)
    {
        let original = from
            .meshes
            .iter()
            .position(|o| o.record.name == m.record.name && o.record.vertices == m.record.vertices)
            .unwrap_or_else(|| panic!("来源中没有 {}", m.record.name));
        assert_eq!(
            moved.geometry(id).unwrap().positions,
            from.geometry(original).unwrap().positions
        );
        let found = moved.trace(id).unwrap();
        let material = found.materials.first().expect("材质随模型迁移");
        assert!(
            material.maps.iter().all(|map| map.file.is_some()),
            "{}",
            m.record.name
        );
        checked += 1;
    }
    assert!(checked > 0);

    let undo: Request = serde_json::from_value(json!({"op": "undo"})).unwrap();
    let plan = transfer(&moved, &undo, None).unwrap();
    transfer(&moved, &undo, json!(plan)["token"].as_str()).unwrap();
    assert!(!dir.path().join("Resource/moved_kit.brf").exists());
    assert_eq!(fs::read(dir.path().join("module.ini")).unwrap(), ini);
}

/// 动作表按动作切开，保留每行的原文和换行。
fn action_blocks(table: &str) -> Vec<(String, String)> {
    let mut lines = table.split_inclusive('\n').skip(1);
    let mut blocks = vec![];
    while let Some(head) = lines.next() {
        let mut words = head.split_whitespace();
        let name = words.next().unwrap().to_owned();
        let rows = words.last().unwrap().parse().unwrap();
        let body: String = lines.by_ref().take(rows).collect();
        blocks.push((name, format!("{head}{body}")));
    }
    blocks
}

/// 把真实 MOD 自带的动作搬进另一个 MOD。脚本按顺序号引用动作，所以原有动作的位置不能变，
/// 没选中的动作连空白和换行都不能变。
fn move_actions(source: &Path, from: &Catalog, target: &Path) {
    let own = |clip: Option<usize>| {
        let clip = clip.map(|i| from.animations[i].source);
        clip.is_some_and(|s| from.summary.archives[s].origin == "mod")
    };
    let actions = from.roster.actions.iter().enumerate();
    let picked: Vec<usize> = actions
        .filter(|(_, a)| a.variants.iter().all(|v| own(v.clip)))
        .map(|(i, _)| i)
        .take(12)
        .collect();
    if picked.is_empty() {
        return;
    }
    let names: Vec<_> = picked
        .iter()
        .map(|&i| &from.roster.actions[i].name)
        .collect();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("actions.txt");
    copy(&target.join("Resource"), &dir.path().join("Resource"));
    fs::copy(target.join("module.ini"), dir.path().join("module.ini")).unwrap();
    // 目标少一个动作，迁移后应加在末尾
    let table = fs::read_to_string(target.join("actions.txt")).unwrap();
    let mut old = action_blocks(&table);
    old.retain(|(name, _)| name != names[0]);
    let ending = if table.contains("\r\n") { "\r\n" } else { "\n" };
    let body: String = old.iter().map(|(_, text)| text.as_str()).collect();
    let before = format!("{}{ending}{body}", old.len());
    fs::write(&path, &before).unwrap();
    let ini = fs::read(dir.path().join("module.ini")).unwrap();

    let to = Catalog::open(dir.path(), None).unwrap();
    let request: Request = serde_json::from_value(json!({
        "op": "action", "source": source, "archive": "moved_motions.brf", "create": true,
        "pick": {"actions": picked}
    }))
    .unwrap();
    let plan = transfer(&to, &request, None).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before, "预览不应写入");
    transfer(&to, &request, json!(plan)["token"].as_str()).unwrap();

    let after = fs::read_to_string(&path).unwrap();
    let new = action_blocks(&after);
    assert_eq!(after.lines().next().unwrap().trim(), new.len().to_string());
    assert_eq!(&new[old.len()].0, names[0], "新动作接在末尾");
    for (old, new) in old.iter().zip(&new) {
        assert_eq!(old.0, new.0, "原有动作的顺序号不变");
        assert!(
            names.contains(&&old.0) || old.1 == new.1,
            "{} 不应改动",
            old.0
        );
    }
    let columns = |text: &str| text.lines().next().unwrap().split_whitespace().count();
    assert!(new.iter().all(|b| columns(&b.1) == columns(&old[0].1)));
    assert_eq!(after.matches('\n').count(), after.matches(ending).count());

    let moved = Catalog::open(dir.path(), None).unwrap();
    for name in &names {
        let find = |c: &Catalog| c.roster.actions.iter().rposition(|a| a.name == **name);
        let old = &from.roster.actions[find(from).unwrap()];
        let new = &moved.roster.actions[find(&moved).unwrap()];
        assert_eq!(new.variants.len(), old.variants.len());
        for (a, b) in new.variants.iter().zip(&old.variants) {
            assert_eq!((a.start, a.end, a.seconds), (b.start, b.end, b.seconds));
            let a = moved.clip(a.clip.expect("动画随动作迁移")).unwrap();
            let b = from.clip(b.clip.unwrap()).unwrap();
            assert_eq!(a.rotations, b.rotations, "{name}");
            assert_eq!(a.translation, b.translation, "{name}");
        }
    }

    let undo: Request = serde_json::from_value(json!({"op": "undo"})).unwrap();
    let plan = transfer(&moved, &undo, None).unwrap();
    transfer(&moved, &undo, json!(plan)["token"].as_str()).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert_eq!(fs::read(dir.path().join("module.ini")).unwrap(), ini);
    assert!(!dir.path().join("Resource/moved_motions.brf").exists());
    let (a, b) = (&from.summary.module, target.file_name().unwrap());
    eprintln!("{a} → {}：{} 个动作", b.display(), names.len());
}

#[test]
fn actions_move_between_real_modules_and_keep_their_numbers() {
    let modules = available();
    for (name, source) in &modules {
        let from = Catalog::open(source, None).unwrap();
        // 战团格式的目标用 gekokujo，骑砍 1 格式的用 swconquest
        for (_, target) in modules
            .iter()
            .filter(|(n, _)| n != name && matches!(*n, "gekokujo" | "swconquest"))
        {
            move_actions(source, &from, target);
        }
    }
}

/// The Last Days 的 uruk_meshes.brf 含有非有限坐标，其余资源仍可使用。
#[test]
fn a_module_with_a_broken_mesh_still_opens() {
    let Some(root) = corpus("tld") else { return };
    let c = Catalog::open(&root, None).unwrap();
    let report = resources::check(&c, true).unwrap();
    let broken: Vec<_> = report["issues"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["type"] == "geometry")
        .map(|i| {
            c.meshes[i["mesh"].as_u64().unwrap() as usize]
                .record
                .name
                .as_str()
        })
        .collect();
    assert_eq!(broken, ["uruk_mordor_light_mail_a_orc.lod2"]);
}

/// 传输中断的真实资源包只影响自己。
#[test]
fn a_truncated_archive_is_reported_and_skipped() {
    let Some(root) = corpus("gekokujo") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    copy(&root.join("Resource"), &dir.path().join("Resource"));
    fs::copy(root.join("module.ini"), dir.path().join("module.ini")).unwrap();
    let whole = Catalog::open(dir.path(), None).unwrap();
    for cut in [3, 40, 1000] {
        let path = dir.path().join("Resource/gekokujo_trees.brf");
        let bytes = fs::read(root.join("Resource/gekokujo_trees.brf")).unwrap();
        fs::write(&path, &bytes[..bytes.len() - cut]).unwrap();
        let c = Catalog::open(dir.path(), None).unwrap();
        let broken: Vec<_> = c
            .summary
            .archives
            .iter()
            .filter(|a| a.error.is_some())
            .collect();
        assert_eq!(broken.len(), 1);
        assert_eq!(broken[0].file, "gekokujo_trees.brf");
        let lost = whole
            .meshes
            .iter()
            .filter(|m| whole.summary.archives[m.source].file == "gekokujo_trees.brf")
            .count();
        assert_eq!(c.meshes.len(), whole.meshes.len() - lost);
        let report = resources::check(&c, false).unwrap();
        assert_eq!(report["issues"][0]["type"], "archive");
    }
}

/// 常驻服务与一次性命令行对同一查询给出相同结果，文件变化后自动重新读取。
#[test]
fn the_server_answers_like_the_command_line() {
    let Some(root) = corpus("gekokujo") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    copy(&root, &dir.path().join("mod"));
    let module = dir.path().join("mod");
    let program = env!("CARGO_BIN_EXE_openbrf-studio");
    let once = |args: &[&str]| -> Value {
        let out = Command::new(program)
            .args(["--json", "--module"])
            .arg(&module)
            .args(args)
            .output()
            .unwrap();
        let text = if out.status.success() {
            out.stdout
        } else {
            out.stderr
        };
        serde_json::from_slice(&text).unwrap()
    };
    // CLI 可自动找到本体。常驻服务需显式传入同一目录，确保比较相同的数据源。
    let mut command = Command::new(program);
    if let Some(game) = Catalog::open(&module, None).unwrap().directories().1 {
        command.arg("--game").arg(game);
    }
    let mut child = command
        .arg("--module")
        .arg(&module)
        .arg("serve")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut lines = std::io::BufRead::lines(std::io::BufReader::new(child.stdout.take().unwrap()));
    let mut ask = |tool: &str, arguments: Value| -> Value {
        let request = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
            "params":{"name":tool,"arguments":arguments}});
        writeln!(input, "{request}").unwrap();
        let reply: Value = serde_json::from_str(&lines.next().unwrap().unwrap()).unwrap();
        serde_json::from_str(reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap()
    };
    let queries: [&[&str]; 9] = [
        &["scan"],
        &["list", "meshes", "birch"],
        &["list", "troops", "samurai"],
        &["uses", "texture", "bark_birch"],
        &["uses", "material", "bark_pine"],
        &["troop", "10"],
        &["texture", "bark_birch.dds"],
        &["check", "--deep"],
        &["trace", "不存在的网格"],
    ];
    for args in queries {
        assert_eq!(ask("query", json!({"args": args})), once(args), "{args:?}");
    }
    let batch = ask("query", json!({"batch": queries}));
    for (args, result) in queries.iter().zip(batch.as_array().unwrap()) {
        assert_eq!(*result, once(args), "批量 {args:?}");
    }
    // 写入走单独的工具
    let refused = ask("query", json!({"args": ["edit", "--apply", "x"]}));
    assert!(refused["error"].is_string());
    let outside = ask(
        "query",
        json!({"args": ["scan"], "module": env!("CARGO_MANIFEST_DIR")}),
    );
    assert!(outside["error"].as_str().unwrap().contains("允许"));

    // 迁移请求写成数组也不能读到允许目录之外
    let elsewhere = tempfile::tempdir().unwrap();
    let secret = elsewhere.path().join("a.dds");
    fs::copy(module.join("Textures/bark_birch.dds"), &secret).unwrap();
    let named = json!({"op": "dds", "archive": "a.brf", "create": true, "file": secret});
    // 按 Request 的字段顺序排列
    let listed = json!([
        "dds",
        "a.brf",
        true,
        null,
        null,
        null,
        {},
        null,
        secret,
        null,
        null,
        null,
        null,
        null,
        null
    ]);
    serde_json::from_value::<Request>(listed.clone()).expect("数组写法同样能解析");
    for request in [named, listed] {
        let refused = ask(
            "query",
            json!({"args": ["transfer", "--request", request.to_string()]}),
        );
        assert!(refused["error"].is_string(), "{request}");
        assert!(refused["files"].is_null());
    }
    let out = elsewhere.path().join("out.png");
    let refused = ask(
        "write",
        json!({"args": ["texture", "bark_birch.dds", "--out", out]}),
    );
    assert!(refused["error"].as_str().unwrap().contains("允许"));
    assert!(!out.exists());

    let before = ask("query", json!({"args": ["scan"]}))["mesh_count"]
        .as_u64()
        .unwrap();
    fs::remove_file(module.join("Resource/gekokujo_trees.brf")).unwrap();
    let after = ask("query", json!({"args": ["scan"]}));
    assert!(after["mesh_count"].as_u64().unwrap() < before);
    assert_eq!(after, once(&["scan"]));
    drop(input);
    assert!(child.wait().unwrap().success());
}

/// 首次打开、复用上次结果和停用缓存时，全部查询的输出相同。资源包变化后重新解析。
#[test]
fn reused_results_equal_a_fresh_parse() {
    for name in ["gekokujo", "pendor", "tld"] {
        let Some(root) = corpus(name) else { continue };
        let cache = tempfile::tempdir().unwrap();
        let run = |cache: &Path, module: &Path, args: &[&str]| {
            let out = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
                .env("OPENBRF_STUDIO_CACHE", cache)
                .args(["--json", "--module"])
                .arg(module)
                .args(args)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            out.stdout
        };
        for args in [
            &["scan"][..],
            &["list", "meshes"],
            &["list", "materials"],
            &["list", "textures"],
            &["list", "animations"],
            &["check", "--deep"],
        ] {
            let fresh = run(Path::new(""), &root, args);
            let first = run(cache.path(), &root, args);
            let reused = run(cache.path(), &root, args);
            assert!(fresh == first && fresh == reused, "{name} {args:?}");
        }
        assert_eq!(
            fs::read_dir(cache.path()).unwrap().count(),
            1,
            "{name} 没有写入索引"
        );
        // 损坏的索引当作不存在
        let index = fs::read_dir(cache.path())
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let bytes = fs::read(&index).unwrap();
        fs::write(&index, &bytes[..bytes.len() / 2]).unwrap();
        let fresh = run(Path::new(""), &root, &["scan"]);
        assert_eq!(fresh, run(cache.path(), &root, &["scan"]), "{name}");
    }
    let Some(root) = corpus("gekokujo") else {
        return;
    };
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    copy(&root.join("Resource"), &dir.path().join("Resource"));
    fs::copy(root.join("module.ini"), dir.path().join("module.ini")).unwrap();
    let count = || -> u64 {
        let out = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
            .env("OPENBRF_STUDIO_CACHE", cache.path())
            .args(["--json", "--module"])
            .arg(dir.path())
            .arg("scan")
            .output()
            .unwrap();
        serde_json::from_slice::<Value>(&out.stdout).unwrap()["mesh_count"]
            .as_u64()
            .unwrap()
    };
    let before = count();
    let (trees, rocks) = ("Resource/gekokujo_trees.brf", "Resource/gekokujo_rocks.brf");
    fs::copy(root.join(rocks), dir.path().join(trees)).unwrap();
    assert!(count() < before, "替换资源包后仍在使用旧结果");
}

/// 每个真实兵种都能组合出穿戴方案，组合结果只引用存在的网格。
#[test]
fn every_troop_can_be_dressed() {
    for (name, root) in available() {
        let c = Catalog::open(&root, None).unwrap();
        for troop in &c.roster.troops {
            for seed in [0, 7] {
                let outfit = c
                    .outfit(&Selection {
                        troop: Some(troop.index),
                        seed,
                        ..Default::default()
                    })
                    .unwrap_or_else(|e| panic!("{name} {}：{e:#}", troop.id));
                assert!(outfit.parts.iter().all(|p| p.mesh < c.meshes.len()));
                for (slot, &item) in &outfit.worn {
                    assert_eq!(c.roster.items[item].slot, *slot, "{name} {}", troop.id);
                }
            }
        }
        eprintln!("{name}：{} 名兵种", c.roster.troops.len());
    }
}

/// 与 Studio 0.2.0 的 Three.js 出图相比，轮廓重合，颜色只有抗锯齿和 mip 的细微差别。
#[cfg(feature = "render")]
#[test]
fn renders_match_the_webgl_reference() {
    let Some(root) = corpus("gekokujo") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let images = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference/images");
    let read = |path: &Path| {
        let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(path).unwrap()))
            .read_info()
            .unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut pixels).unwrap();
        let step = info.color_type.samples();
        pixels
            .chunks_exact(step)
            .map(|p| [p[0], p[1], p[2]])
            .collect::<Vec<_>>()
    };
    // 树叶不参与比较：旧版重新生成 mip，这里使用 DDS 自带的 mip，远处的镂空边缘不同
    for (mesh, mode, group) in [
        ("birch_old_1", "map", false),
        ("cypress_dead_2", "map", false),
        ("maple_red_2", "map", false),
        ("birch_old_4", "clay", true),
        ("cypress_dead_2", "wire", false),
    ] {
        let out = dir.path().join(format!("{mesh}-{mode}.png"));
        let result = Command::new(env!("CARGO_BIN_EXE_openbrf-studio"))
            .args(["--json", "--module"])
            .arg(&root)
            .args(["render", "--mesh", mesh, "--mode", mode])
            .args(group.then_some("--group"))
            .args(["--width", "400", "--height", "400", "--out"])
            .arg(&out)
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let (new, old) = (read(&out), read(&images.join(format!("{mesh}-{mode}.png"))));
        assert_eq!(new.len(), old.len());
        let background = [0x29i32, 0x32, 0x3e];
        let covered = |p: &[u8; 3]| {
            p.iter()
                .zip(background)
                .any(|(&v, b)| (i32::from(v) - b).abs() > 6)
        };
        let (mut both, mut either, mut difference) = (0, 0, 0);
        for (a, b) in new.iter().zip(&old) {
            let (x, y) = (covered(a), covered(b));
            either += u32::from(x || y);
            if x && y {
                both += 1;
                let sum: u32 = a
                    .iter()
                    .zip(b)
                    .map(|(&a, &b)| u32::from(a.abs_diff(b)))
                    .sum();
                difference += sum;
            }
        }
        let overlap = f64::from(both) / f64::from(either);
        let average = f64::from(difference) / f64::from(both) / 3.;
        eprintln!("{mesh} {mode}：重合 {overlap:.3}，平均差 {average:.2}");
        assert!(both > 1000, "{mesh} 画面为空");
        if mode == "wire" {
            // 一像素宽的线由设备决定落在哪些像素，只核对位置
            assert!(overlap > 0.88, "{mesh} 线框重合 {overlap:.3}");
            continue;
        }
        assert!(overlap > 0.93, "{mesh} 轮廓重合 {overlap:.3}");
        assert!(average < 10., "{mesh} 平均颜色差 {average:.2}");
    }
}
