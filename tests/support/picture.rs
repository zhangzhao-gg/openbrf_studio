/*
 * [INPUT]: 正在运行的无界面窗口
 * [OUTPUT]: 把当前画面写成 HTML，可用浏览器打开或截图
 * [POS]: 检查界面布局时使用，设置 OPENBRF_PICTURES 目录后才写文件
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{EngineConfig, Headless, PathBuf};
use nsh_core::{MountItem, NodeId, TextAlign};
use std::{
    collections::HashMap,
    fmt::Write,
    fs,
    sync::{Arc, Mutex},
};

#[derive(Default)]
struct Look {
    background: u32,
    opacity: f32,
    borders: ([f32; 4], [u32; 4]),
    /// 输入框的占位文字，内容在写画面时读取。
    input: Option<String>,
    label: Option<Arc<str>>,
    scene: bool,
}

/// 记下每个控件的颜色和边框，画面本身由测试引擎排版。
#[derive(Clone, Default)]
pub(super) struct Pictures(Arc<Mutex<HashMap<NodeId, Look>>>);

fn css(color: u32) -> String {
    format!("#{color:08x}")
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;")
}

impl Pictures {
    /// 打开一个窗口并从第一帧开始记录。写画面时按系统字体排版，与屏幕上的宽度一致。
    pub fn open(config: EngineConfig) -> (Headless, Self) {
        #[cfg(windows)]
        let mut app = if std::env::var_os("OPENBRF_PICTURES").is_some() {
            Headless::start_with_text_engine(
                config,
                nsh_platform_windows::DWriteTextEngine::default,
            )
        } else {
            Headless::start(config)
        }
        .unwrap();
        #[cfg(not(windows))]
        let mut app = Headless::start(config).unwrap();
        let pictures = Self::watch(&mut app);
        app.wait_for("id:browser").unwrap();
        (app, pictures)
    }

    fn watch(app: &mut Headless) -> Self {
        let looks = Self::default();
        let kept = looks.clone();
        app.observe(move |_, batch| {
            let mut looks = kept.0.lock().unwrap();
            for item in &batch.items {
                match item {
                    MountItem::ViewStyle { id, style } => {
                        let look = looks.entry(*id).or_default();
                        look.background = style.background_color.0;
                        look.opacity = style.opacity;
                        look.borders = (
                            style.borders.widths.to_array().map(|w| w.0),
                            style.borders.colors.map(|c| c.0),
                        );
                    }
                    MountItem::GpuView { id, .. } => looks.entry(*id).or_default().scene = true,
                    MountItem::Input { id, config } => {
                        let look = looks.entry(*id).or_default();
                        look.input = Some(config.placeholder.clone());
                    }
                    MountItem::ViewProps { id, props } => {
                        let look = looks.entry(*id).or_default();
                        look.label.clone_from(&props.accessibility.label);
                    }
                    _ => {}
                }
            }
        });
        looks
    }

    /// 写下 `<名称>.html`，三维画面用窗口自己的导出功能取得。
    pub fn take(&self, app: &mut Headless, name: &str) {
        let Some(folder) = std::env::var_os("OPENBRF_PICTURES").map(PathBuf::from) else {
            return;
        };
        fs::create_dir_all(&folder).unwrap();
        let scene = folder.join(format!("{name}.scene.png"));
        if !app.screen().matches("id:dialog").unwrap() {
            // 导出不会覆盖已有文件，先去掉上一次的画面
            let _ = fs::remove_file(&scene);
            app.on_save_dialog(Some(scene)).unwrap();
            let (menu, command, done) = if app.screen().matches("label:更多").unwrap() {
                ("label:更多", "导出 PNG…", "text:/已导出/")
            } else {
                ("label:More", "Export PNG…", "text:/^Exported/")
            };
            app.press(menu).unwrap();
            app.choose_menu_item(command).unwrap();
            app.wait_for(done).unwrap();
        }
        let looks = self.0.lock().unwrap();
        let mut out = String::from(
            "<!doctype html><meta charset=utf-8><style>*{box-sizing:border-box;margin:0}body{background:#161a20;width:1280px;height:820px;overflow:hidden;font-family:'Microsoft YaHei',sans-serif}div{position:absolute;white-space:pre-wrap}</style>",
        );
        let nodes = app.screen().layout_nodes();
        let mut clips: HashMap<NodeId, [f32; 4]> = HashMap::new();
        for node in &nodes {
            let b = node.bounds;
            let (x, y) = (b.origin.x.0, b.origin.y.0);
            let (w, h) = (b.size.width.0, b.size.height.0);
            let around = clips.get(&node.parent).copied();
            let clip = around.unwrap_or([0., 0., 1280., 820.]);
            let own = [
                x.max(clip[0]),
                y.max(clip[1]),
                (x + w).min(clip[2]),
                (y + h).min(clip[3]),
            ];
            let clipping = node.clips || node.scroll.is_some();
            clips.insert(node.id, if clipping { own } else { clip });
            if node.hidden || own[2] <= own[0] || own[3] <= own[1] {
                continue;
            }
            let inset = format!(
                "clip-path:inset({}px {}px {}px {}px)",
                (clip[1] - y).max(0.),
                (x + w - clip[2]).max(0.),
                (y + h - clip[3]).max(0.),
                (clip[0] - x).max(0.)
            );
            let base = format!("left:{x}px;top:{y}px;width:{w}px;height:{h}px;{inset}");
            if looks.get(&node.id).is_some_and(|l| l.scene) {
                write!(
                    out,
                    "<div style=\"{base};background:center/cover url({name}.scene.png)\"></div>"
                )
                .unwrap();
                continue;
            }
            if let Some(look) = looks.get(&node.id) {
                let round = node.corners.map(|c| format!("{}px", c.0)).join(" ");
                let (widths, colors) = look.borders;
                let mut style = format!("{base};border-radius:{round};opacity:{}", look.opacity);
                if look.background & 0xff != 0 {
                    write!(style, ";background:{}", css(look.background)).unwrap();
                }
                for (side, (width, color)) in ["top", "right", "bottom", "left"]
                    .iter()
                    .zip(widths.into_iter().zip(colors))
                {
                    if width > 0. {
                        write!(style, ";border-{side}:{width}px solid {}", css(color)).unwrap();
                    }
                }
                let content = look.input.as_ref().map_or(String::new(), |hint| {
                    let label = look.label.as_deref().unwrap_or_default();
                    let text = app.screen().input_text(&format!("label:{label}"));
                    let text = text.ok().flatten().unwrap_or_default();
                    let (shown, color) = if text.is_empty() { (hint.as_str(), "#7f8a97") } else { (text, "#d4dbe4") };
                    format!("<span style=\"color:{color};font-size:14px;line-height:{h}px;padding-left:10px;white-space:nowrap\">{}</span>", escape(shown))
                });
                write!(out, "<div style=\"{style}\">{content}</div>").unwrap();
            }
            if let Some(text) = &node.text {
                let c = text.content;
                let Some(run) = text.text.spans.first() else {
                    continue;
                };
                let s = &run.style;
                let line = if s.line_height.0 > 0. {
                    s.line_height.0
                } else {
                    s.font_size.0 * 1.35
                };
                let one = if text.text.max_lines == 1 {
                    "white-space:nowrap;"
                } else {
                    ""
                };
                let align = match text.text.align {
                    TextAlign::Right => "right",
                    TextAlign::Center => "center",
                    _ => "left",
                };
                write!(
                    out,
                    "<div style=\"left:{}px;top:{}px;width:{}px;height:{}px;font-size:{}px;font-weight:{};line-height:{line}px;color:{};text-align:{align};{one}clip-path:inset({}px {}px {}px {}px)\">{}</div>",
                    c.origin.x.0, c.origin.y.0, c.size.width.0 + 1., c.size.height.0.max(line),
                    s.font_size.0, s.font_weight, css(s.color.0),
                    (clip[1] - c.origin.y.0).max(0.), (c.origin.x.0 + c.size.width.0 - clip[2]).max(0.),
                    (c.origin.y.0 + c.size.height.0 - clip[3]).max(0.), (clip[0] - c.origin.x.0).max(0.),
                    escape(&text.text.text)
                )
                .unwrap();
            }
        }
        fs::write(folder.join(format!("{name}.html")), out).unwrap();
    }
}
