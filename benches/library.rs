/*
 * [INPUT]: 环境变量 WARBAND_DIR 或已下载的语料
 * [OUTPUT]: 真实 MOD 上各核心操作的单次耗时
 * [POS]: 性能回归的对照工具，cargo bench 运行
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use openbrf_studio::{
    Catalog, resources,
    viewport::{Camera, Mode, Offscreen, View},
    warband::Selection,
};
use std::{env, hint::black_box, path::PathBuf, time::Instant};

/// 多轮取最快一轮，减少其他程序的干扰。
fn time<R>(name: &str, count: usize, mut work: impl FnMut(usize) -> R) {
    let best = (0..5)
        .map(|_| {
            let start = Instant::now();
            for i in 0..count {
                black_box(work(i));
            }
            start.elapsed().as_secs_f64() * 1e6 / count as f64
        })
        .fold(f64::INFINITY, f64::min);
    println!("{name:<24}{best:>12.2} µs");
}

fn main() {
    let game = env::var_os("WARBAND_DIR").map(PathBuf::from);
    let module = game.as_ref().map_or_else(
        || PathBuf::from(".local/corpus/undead-calradia"),
        |g| {
            g.join("Modules")
                .join(env::var("MODULE").unwrap_or("Native".into()))
        },
    );
    let open = || Catalog::open(&module, game.as_deref()).expect("打开 MOD");
    println!("{}", module.display());
    time("打开", 1, |_| open());
    let c = open();
    let (troops, meshes, images) = (c.roster.troops.len(), c.meshes.len(), c.images.len());
    let dress = |i: usize| Selection {
        troop: Some(i * 7 % troops),
        ..Default::default()
    };
    time("检测文件变化", 100, |_| c.changed());
    time("兵种试穿", 500, |i| c.preview(&dress(i)).unwrap());
    time("反查贴图", 500, |i| {
        let name = &c.images[i * 3 % images].name;
        resources::users(&c, resources::Reference::Texture, name).unwrap()
    });
    time("读取网格", 500, |i| c.geometry(i * 13 % meshes));
    time("引用检查", 3, |_| resources::check(&c, false).unwrap());
    time("深度检查", 1, |_| {
        resources::check(&open(), true).unwrap()
    });
    time("装配兵种场景", 20, |i| {
        c.outfit_scene(&dress(i), false)
    });
    let mut gpu = Offscreen::new().expect("打开 GPU");
    let scenes: Vec<_> = (0..20)
        .filter_map(|i| c.outfit_scene(&dress(i), false).ok())
        .collect();
    time("绘制 1280×820 并读回", scenes.len(), |i| {
        let scenes = [&scenes[i]];
        let mut camera = Camera::new(1280. / 820.);
        camera.frame(&scenes, 0., false);
        let view = View {
            scenes: &scenes,
            camera,
            mode: Mode::Map,
            grid: false,
            axes: false,
            background: [0.; 4],
        };
        gpu.render(1280, 820, &view).unwrap()
    });
}
