/*
 * [INPUT]: 用户选择的 MOD、页面、筛选条件、试穿改动与尚未写入的修改
 * [OUTPUT]: 列表行、侧栏状态、默认单独展示的装备与可选试穿舞台
 * [POS]: 管理界面状态与后台装配，浏览操作见 model/browse.rs
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod browse;

use super::{
    dialogs::Dialog,
    filter::{self, Filter, Page, Scope},
    selection::{Families, Selection},
    stage::{Actor, Motions, Stage},
    timeline::Cut,
    words::{Language, explain, say, tr},
};
use crate::{
    Catalog, Entry, Material,
    resources::Info,
    transfer::Creature,
    viewport::{Channel, Draft, Orientation, Scene},
    warband::{Bodies, Capsule, Selection as Outfit},
};
use nsh_core::prelude::*;
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::Arc};

struct Loaded {
    catalog: Catalog,
    families: Families,
    /// 按编号排列的材质，列表逐行读取时不必重新排序。
    materials: Vec<Entry<Material>>,
    creatures: Vec<Creature>,
    machines: Vec<Creature>,
}

/// 打开的 MOD，克隆只增加引用。
#[derive(Clone)]
pub struct Library(Arc<Loaded>);

impl Library {
    fn new(catalog: Catalog) -> Self {
        let families = Families::new(catalog.mesh_families());
        let materials = catalog.materials().cloned().collect();
        let creatures = catalog.creatures();
        let machines = catalog.machines();
        Self(Arc::new(Loaded {
            creatures,
            machines,
            catalog,
            families,
            materials,
        }))
    }
    /// 从外来模型导入过的生物。
    pub fn creatures(&self) -> &[Creature] {
        &self.0.creatures
    }
    /// 拆成零件导入过的机械。
    pub fn machines(&self) -> &[Creature] {
        &self.0.machines
    }
    pub fn families(&self) -> &Families {
        &self.0.families
    }
    pub fn material(&self, id: usize) -> Option<&Entry<Material>> {
        self.0.materials.get(id)
    }
    /// 贴图序列的一帧，普通贴图返回自身。
    pub fn frame_image(&self, id: usize, frame: usize) -> Option<usize> {
        let image = self.images.get(id)?;
        if image.frames.is_empty() {
            return image.file.is_some().then_some(id);
        }
        image.frames.get(frame).copied().flatten()
    }
}

impl PartialEq for Library {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl std::ops::Deref for Library {
    type Target = Catalog;
    fn deref(&self) -> &Catalog {
        &self.0.catalog
    }
}

/// 视口里当前角色的动作选择。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Playback {
    pub actor: bool,
    pub action: String,
    pub actions: Vec<String>,
    /// 各变体能否用于当前骨架。
    pub variants: Vec<bool>,
    pub variant: usize,
    pub seconds: f32,
}

/// 视口里的骨架，和还没有写入的受击范围。
#[derive(Clone, PartialEq, Default)]
pub struct Rig {
    /// 骨架在资源库中的编号。
    pub skeleton: Option<usize>,
    /// 读取时的受击范围，文件里没有这副骨架时为空。
    pub known: Option<Bodies>,
    pub capsules: Vec<Option<Capsule>>,
}

impl Rig {
    fn new(c: &Catalog, skeleton: Option<usize>) -> anyhow::Result<Self> {
        let Some(record) = skeleton.and_then(|id| Some(&c.skeletons.get(id)?.record)) else {
            return Ok(Self::default());
        };
        let known = c.bodies(&record.name)?;
        let mut capsules = known.as_ref().map_or(vec![], |b| b.capsules.clone());
        capsules.resize(record.bones.len(), None);
        Ok(Self {
            skeleton,
            known,
            capsules,
        })
    }

    /// 改动过的骨骼。
    pub fn changes(&self) -> impl Iterator<Item = usize> {
        let old = self.known.as_ref().map_or(&[][..], |b| &b.capsules);
        let now = self.capsules.iter().enumerate();
        now.filter(|(i, c)| old.get(*i).copied().flatten() != **c)
            .map(|(i, _)| i)
    }
}

/// 平面查看的贴图。材质页可以换看各个通道。
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Flat {
    /// 材质页正在看第几个贴图通道。
    pub layer: usize,
    pub channel: Channel,
    pub frame: usize,
    pub playing: bool,
    /// 正在显示的贴图和它的文件信息。
    pub shown: Option<(usize, Info)>,
}

/// 离开页面时记住的筛选与选择。
#[derive(Clone, PartialEq, Default)]
struct Memory {
    filter: Filter,
    selection: Selection,
}

/// 重新扫描后按来源和名称找回选择。
struct Kept {
    page: Page,
    keys: Vec<String>,
    current: usize,
    explicit: bool,
}

#[derive(Clone, Copy)]
pub struct Model {
    pub library: Signal<Option<Library>>,
    /// 界面语言，改变时整个窗口重新建立。
    pub language: Signal<Language>,
    /// 正在读取 MOD，期间不接受新的写入。
    pub opening: Signal<bool>,
    /// 正在装配视口内容。
    pub loading: Signal<bool>,
    pub status: Signal<String>,
    pub details: Signal<bool>,
    pub focus_mode: Signal<bool>,
    pub page: Signal<Page>,
    /// 资源页上次看的类型。
    pub asset: Signal<Page>,
    pub filter: Signal<Filter>,
    pub rows: Signal<Vec<usize>>,
    pub selection: Signal<Selection>,
    pub outfit: Signal<Outfit>,
    pub draft: Signal<Draft>,
    pub warnings: Signal<Vec<String>>,
    pub playback: Signal<Playback>,
    pub playing: Signal<bool>,
    pub phase: Signal<f32>,
    pub angle: Signal<f32>,
    pub mounted: Signal<bool>,
    /// 显示动作的时间轴。
    pub timeline: Signal<bool>,
    /// 显示骨骼。蒙皮网格此时挂上骨架，可以播放动作。
    pub rigged: Signal<bool>,
    /// 网格页指定的骨架，为空时按网格判断。
    pub skeleton: Signal<Option<usize>>,
    /// 选中的骨骼。
    pub bone: Signal<Option<usize>>,
    /// 正在使用的骨架和它的受击范围。
    pub rig: Signal<Rig>,
    /// 在视口里显示受击范围。
    pub shells: Signal<bool>,
    /// 正在播放的动作在动作表里的一行，和还没有写入的修改。
    pub cut: Signal<Option<Cut>>,
    pub pinned: Signal<Option<String>>,
    pub picked: Signal<Option<usize>>,
    pub flat: Signal<Flat>,
    pub dialog: Signal<Option<Dialog>>,
    /// 属性栏正在编辑网格资源。
    pub editing: Signal<bool>,
    /// 需要滚动到可见处的行号。
    pub reveal: Signal<Option<usize>>,
    ticket: Signal<u32>,
    memory: Signal<HashMap<Page, Memory>>,
    stage: Stored<Stage>,
    folders: Signal<(Option<PathBuf>, Option<PathBuf>)>,
    owner: Owner,
}

/// 视口要显示的内容，在后台线程装配。
enum Subject {
    Meshes(Vec<usize>, Draft),
    /// 挂上骨架的网格、指定的骨架和动作
    Rigged(Vec<usize>, Option<usize>, Option<(String, Option<usize>)>),
    Texture(usize, Channel),
    Outfit(Outfit, bool, Option<(String, Option<usize>)>),
}

struct Ready {
    scene: Scene,
    motions: Motions,
    playback: Playback,
    rig: Rig,
    cut: Option<Cut>,
    shown: Option<(usize, Info)>,
}

fn prepare(c: &Library, subject: Subject) -> anyhow::Result<Ready> {
    let still = |scene| Ready {
        scene,
        motions: (None, None),
        playback: Playback::default(),
        rig: Rig::default(),
        cut: None,
        shown: None,
    };
    let (mut scene, action) = match subject {
        Subject::Meshes(ids, draft) => return Ok(still(c.mesh_scene_with(&ids, &draft)?)),
        Subject::Texture(id, channel) => {
            return Ok(Ready {
                shown: Some((id, c.image_info(id, None)?)),
                ..still(c.texture_scene(id, channel)?)
            });
        }
        Subject::Rigged(ids, skeleton, action) => match c.rig_scene(&ids, skeleton) {
            Ok(scene) => (scene, action),
            // 没有蒙皮或找不到骨架时照常显示网格，并说明原因
            Err(e) => {
                let mut scene = c.mesh_scene(&ids)?;
                scene.warnings.push(format!("{e:#}"));
                return Ok(still(scene));
            }
        },
        Subject::Outfit(outfit, mounted, action) => (c.outfit_scene(&outfit, mounted)?, action),
    };
    if !scene.is_actor() {
        return Ok(still(scene));
    }
    let actions = c.playable(&scene);
    let (action, wanted) = action.unzip();
    let action = action
        .into_iter()
        .chain([scene.action.to_owned(), "stand".to_owned()])
        .find(|name| actions.contains(name) || name == "bind")
        .unwrap_or_else(|| "bind".to_owned());
    let variants = c.variants(&scene, &action);
    let variant = wanted
        .flatten()
        .filter(|&i| variants.get(i) == Some(&true))
        .or_else(|| variants.iter().position(|&fits| fits));
    let motions = scene.motions(c, &action, variant);
    let seconds = motions.0.as_ref().map_or(0., |m| m.seconds);
    let rig = Rig::new(c, scene.skeleton).unwrap_or_else(|e| {
        scene.warnings.push(format!("{e:#}"));
        Rig::default()
    });
    let clip = motions.0.as_ref().map(|m| &m.clip);
    let cut = clip.and_then(|clip| Cut::new(c, scene.skeleton, &action, variant?, clip));
    Ok(Ready {
        scene,
        cut,
        motions,
        rig,
        shown: None,
        playback: Playback {
            actor: true,
            action,
            actions,
            variants,
            variant: variant.unwrap_or_default(),
            seconds,
        },
    })
}

/// 重新扫描前后都能对上的记录标识。
fn key(c: &Catalog, page: Page, id: usize) -> Option<String> {
    let from = |source: usize, name: &str| {
        let a = &c.summary.archives[source];
        format!("{}\n{}\n{name}", a.origin, a.file)
    };
    Some(match page {
        Page::Mesh => {
            let m = c.meshes.get(id)?;
            from(m.source, &m.record.name)
        }
        Page::Material => {
            let m = c.materials().nth(id)?;
            from(m.source, &m.record.name)
        }
        Page::Texture => {
            let t = c.images.get(id)?;
            match t.source {
                Some(source) => from(source, &t.name),
                None => format!("{}\n{:?}\n{:?}\n{}", t.origin, t.folder, t.file, t.name),
            }
        }
        Page::Item => {
            let it = c.roster.items.get(id)?;
            format!("{}\n{}", it.id, it.name)
        }
        Page::Troop => {
            let t = c.roster.troops.get(id)?;
            format!("{}\n{}", t.id, t.name)
        }
    })
}

impl Kept {
    fn new(c: &Catalog, page: Page, chosen: &Selection) -> Option<Self> {
        let current = chosen.ids.iter().position(|&i| Some(i) == chosen.current)?;
        let keys = chosen.ids.iter().map(|&i| key(c, page, i));
        Some(Self {
            page,
            keys: keys.collect::<Option<_>>()?,
            current,
            explicit: chosen.explicit,
        })
    }

    /// 重名或缺件时放弃，不猜测对应关系。
    fn find(&self, c: &Catalog) -> Option<Selection> {
        let mut places: HashMap<&str, Vec<usize>> =
            self.keys.iter().map(|k| (k.as_str(), vec![])).collect();
        for id in 0..filter::count(c, self.page) {
            if let Some(found) = key(c, self.page, id).and_then(|k| places.get_mut(k.as_str())) {
                found.push(id);
            }
        }
        let ids = self.keys.iter().map(|k| match places[k.as_str()][..] {
            [id] => Some(id),
            _ => None,
        });
        let ids = ids.collect::<Option<Vec<_>>>()?;
        let current = ids[self.current];
        let mut chosen = Selection::of(ids, current);
        chosen.explicit = self.explicit;
        Some(chosen)
    }
}

impl Model {
    pub fn new(stage: Stage, language: Language) -> Self {
        language.apply();
        Self {
            library: signal(None),
            language: signal(language),
            opening: signal(false),
            loading: signal(false),
            status: signal(String::new()),
            details: signal(false),
            focus_mode: signal(false),
            page: signal(Page::Troop),
            asset: signal(Page::Mesh),
            filter: signal(Filter::default()),
            rows: signal(vec![]),
            selection: signal(Selection::default()),
            outfit: signal(Outfit::default()),
            draft: signal(Draft::default()),
            warnings: signal(vec![]),
            playback: signal(Playback::default()),
            playing: signal(false),
            phase: signal(0.),
            angle: signal(0.),
            mounted: signal(false),
            timeline: signal(false),
            rigged: signal(false),
            skeleton: signal(None),
            bone: signal(None),
            rig: signal(Rig::default()),
            shells: signal(true),
            cut: signal(None),
            pinned: signal(None),
            picked: signal(None),
            flat: signal(Flat::default()),
            dialog: signal(None),
            editing: signal(false),
            reveal: signal_with(None, SignalEquals::Never),
            ticket: signal(0),
            memory: signal(HashMap::new()),
            stage: stored(stage),
            folders: signal((None, None)),
            owner: Owner::current(),
        }
    }

    /// 在主窗口名下运行。由对话框启动的任务在对话框关闭后继续。
    pub fn task(self, work: impl Future<Output = ()> + 'static) {
        self.owner.run(|| drop(spawn(work)));
    }

    /// 换用另一种语言，下次启动时沿用。
    pub fn speak(self, language: Language) {
        language.apply();
        language.remember();
        self.language.set(language);
    }

    pub fn stage(&self) -> Stage {
        self.stage.get()
    }

    pub fn toggle_focus(self) {
        if !untracked(|| self.editing.get()) {
            self.focus_mode.update(|v| *v = !*v);
            self.reveal_current();
        }
    }

    pub fn toggle_details(self) {
        if untracked(|| self.editing.get()) {
            return;
        }
        batch(|| {
            let was_focused = self.focus_mode.get();
            self.focus_mode.set(false);
            self.details.update(|open| *open = was_focused || !*open);
            if was_focused {
                self.reveal_current();
            }
        });
    }

    pub fn current(self) -> Option<Library> {
        untracked(|| self.library.get())
    }

    pub fn open(self, module: PathBuf, game: Option<PathBuf>, view: Option<Value>) {
        self.load(module, game, view, "", |_| {});
    }

    /// 换成另一个 MOD，本体不变，完成后显示操作回执。
    pub fn switch(self, module: PathBuf, note: String) {
        let game = untracked(|| self.folders.get()).1;
        self.load(module, game, None, note, |_| {});
    }

    /// 换用另一个本体目录。
    pub fn relink(self, game: PathBuf) {
        if let Some(module) = untracked(|| self.folders.get()).0 {
            self.load(module, Some(game), None, "", |_| {});
        }
    }

    /// 重新扫描并恢复当前选择，完成后显示操作回执。
    pub fn reload(self, note: impl Into<String>, then: impl FnOnce(&Library) + 'static) {
        if let (Some(module), game) = untracked(|| self.folders.get()) {
            self.load(module, game, None, note, then);
        }
    }

    fn load(
        self,
        module: PathBuf,
        game: Option<PathBuf>,
        view: Option<Value>,
        note: impl Into<String>,
        then: impl FnOnce(&Library) + 'static,
    ) {
        if untracked(|| self.opening.get()) {
            return;
        }
        let note = note.into();
        let same = untracked(|| self.folders.with(|f| f.0.as_ref() == Some(&module)));
        let kept = self.current().filter(|_| same && view.is_none());
        let kept = kept
            .and_then(|c| untracked(|| self.selection.with(|s| Kept::new(&c, self.page.get(), s))));
        let before = untracked(|| self.status.get());
        self.opening.set(true);
        self.status.set(tr().state.reading.into());
        self.task(async move {
            let path = (module.clone(), game.clone());
            let result =
                blocking(move || Catalog::open(&path.0, path.1.as_deref()).map(Library::new)).await;
            self.opening.set(false);
            let error = match result {
                Ok(Ok(library)) => {
                    let selection = kept
                        .as_ref()
                        .and_then(|k| Some((k.page, k.find(&library)?)));
                    batch(|| {
                        self.status
                            .set(if note.is_empty() && !library.summary.game_found {
                                tr().state.no_game.into()
                            } else {
                                note
                            });
                        self.folders.set((Some(module), game));
                        self.arrange(library.clone(), view.as_ref(), selection);
                    });
                    return then(&library);
                }
                Ok(Err(e)) => explain(&e),
                Err(e) => e.to_string(),
            };
            self.status.set(before);
            self.dialog
                .set(Some(Dialog::notice(tr().state.failed, error)));
        });
    }

    /// 换上新的资源库，恢复或定位选择。
    fn arrange(self, c: Library, view: Option<&Value>, restored: Option<(Page, Selection)>) {
        // 旧编号在新的资源库里可能不存在或指向别的记录
        self.memory.update(HashMap::clear);
        self.selection.set(Selection::default());
        self.pinned.set(None);
        self.editing.set(false);
        self.draft.set(Draft::default());
        self.rig.set(Rig::default());
        self.cut.set(None);
        self.stage().update(|s| s.actors.clear());
        self.library.set(Some(c.clone()));
        let number = |v: &Value| v.as_u64().map(|n| n as usize);
        let located = view.and_then(|view| {
            let page = match view["page"].as_str()? {
                "troop" => Page::Troop,
                "item" => Page::Item,
                _ => Page::Mesh,
            };
            let known = |id: &usize| filter::exists(&c, page, *id);
            let ids: Vec<_> = match view["ids"].as_array() {
                Some(ids) => ids.iter().filter_map(number).filter(known).collect(),
                None => number(&view["id"]).filter(known).into_iter().collect(),
            };
            let first = *ids.first()?;
            Some((page, Selection::of(ids, first)))
        });
        match located.or(restored) {
            Some((page, chosen)) => self.locate(&c, page, chosen),
            None => match filter::example(&c) {
                Some(id) => self.go(Page::Troop, Some(id)),
                None => {
                    let pages = [Page::Mesh, Page::Material, Page::Texture];
                    let first = pages.into_iter().find(|&p| filter::count(&c, p) > 0);
                    self.go(first.unwrap_or(Page::Mesh), None);
                }
            },
        }
    }

    fn locate(self, c: &Library, page: Page, chosen: Selection) {
        let Some(current) = chosen.current else {
            return self.go(page, None);
        };
        if page != Page::Mesh || !chosen.explicit {
            return self.go(page, Some(current));
        }
        let family = c.families().place(&chosen).filter(|p| p.same_level);
        let filter = Filter {
            scope: Scope::All,
            // 不同模型的组合没有共同的名称，列出全部并滚动到当前一件
            query: match family {
                Some(place) => place.family.name.clone(),
                None if chosen.ids.len() == 1 => c.meshes[current].record.name.clone(),
                None => String::new(),
            },
            lod: chosen
                .ids
                .iter()
                .any(|&i| filter::is_lod(&c.meshes[i].record.name)),
            ..Filter::default()
        };
        batch(|| {
            self.leave();
            self.page.set(Page::Mesh);
            self.asset.set(Page::Mesh);
            self.filter.set(filter);
            self.refresh();
            self.choose(chosen, false);
            self.reveal_current();
        });
    }

    fn choose(self, next: Selection, keep: bool) {
        let page = untracked(|| self.page.get());
        let outfit = next.current.map(|id| Self::wear(page, id));
        batch(|| {
            self.editing.set(false);
            self.draft.set(Draft::default());
            self.selection.set(next);
            self.picked.set(None);
            self.outfit.set(outfit.unwrap_or_default());
            self.mounted.set(false);
            self.skeleton.set(None);
            self.flat.update(|f| {
                (f.layer, f.frame, f.playing, f.shown) = (0, 0, false, None);
            });
        });
        if let Some(c) = self.current().filter(|_| page == Page::Material) {
            // 从第一个能显示的通道看起
            let first = untracked(|| self.selection.with(|s| s.current)).and_then(|id| {
                let m = c.material(id)?;
                m.record
                    .maps
                    .iter()
                    .position(|name| c.image_named(m.source, name).is_some())
            });
            self.flat.update(|f| f.layer = first.unwrap_or_default());
        }
        self.show(keep);
    }

    fn wear(page: Page, id: usize) -> Outfit {
        Outfit {
            hand: "auto".into(),
            troop: (page == Page::Troop).then_some(id),
            item: (page == Page::Item).then_some(id),
            bare: (page == Page::Item).then_some(true),
            ..Default::default()
        }
    }

    /// 从单件切换到整个人物时，等新场景装配完成再重新取景。
    pub fn try_on(self, wearer: &str) {
        self.outfit.update(|s| {
            s.bare = Some(wearer == "none");
            s.wearer = wearer.parse().ok();
            s.skin = None;
            s.overrides.clear();
        });
        self.picked.set(None);
        self.mounted.set(false);
        self.angle.set(0.);
        self.show(false);
    }

    /// 改变穿戴并保留镜头和动作进度。
    pub fn dress(self, change: impl FnOnce(&mut Outfit)) {
        self.outfit.update(change);
        let mounts = self.current().is_some_and(|c| {
            untracked(|| self.outfit.with(|o| c.outfit(o)))
                .is_ok_and(|o| o.worn.contains_key("horse"))
        });
        if !mounts {
            self.mounted.set(false);
        }
        self.show(true);
    }

    /// 换一个动作，从头播放。
    pub fn act(self, action: String, variant: Option<usize>) {
        self.phase.set(0.);
        self.stage().update(|s| s.phase = 0.);
        self.stage_selection(true, Some((action, variant)));
    }

    /// 预览尚未写入的修改。
    pub fn try_out(self, draft: Draft) {
        self.draft.set(draft);
        self.show(true);
    }

    /// 换看材质通道、颜色通道或序列帧。
    pub fn look(self, change: impl FnOnce(&mut Flat)) {
        self.flat.update(change);
        self.show(true);
    }

    pub fn show(self, keep: bool) {
        self.stage_selection(keep, None);
    }

    fn empty(self, warning: &str) {
        self.ticket.update(|t| *t += 1);
        self.loading.set(false);
        self.warnings.set(
            Some(warning.to_owned())
                .filter(|w| !w.is_empty())
                .into_iter()
                .collect(),
        );
        self.playback.set(Playback::default());
        self.hang(Rig::default());
        self.cut.set(None);
        self.flat.update(|f| (f.shown, f.playing) = (None, false));
        self.stage().update(|s| s.actors.clear());
    }

    fn stage_selection(self, keep: bool, action: Option<(String, Option<usize>)>) {
        let (page, chosen, outfit, mounted, angle, flat) = untracked(|| {
            (
                self.page.get(),
                self.selection.get(),
                self.outfit.get(),
                self.mounted.get(),
                self.angle.get(),
                self.flat.get(),
            )
        });
        let Some(library) = self.current() else {
            return;
        };
        let Some(first) = chosen.current else {
            return self.empty(if untracked(|| self.rows.with(Vec::is_empty)) {
                tr().common.no_match
            } else {
                tr().state.choose_mesh
            });
        };
        let action = action.or_else(|| {
            let same = untracked(|| self.playback.get());
            (keep && same.actor && same.action.starts_with("ride_") == mounted)
                .then_some((same.action, Some(same.variant)))
        });
        let texture = |id: Option<usize>| {
            let id = id.and_then(|id| library.frame_image(id, flat.frame))?;
            Some(Subject::Texture(id, flat.channel))
        };
        let subject = match page {
            Page::Mesh if untracked(|| self.rigged.get()) => {
                let skeleton = untracked(|| self.skeleton.get());
                Some(Subject::Rigged(chosen.ids, skeleton, action))
            }
            Page::Mesh => {
                let draft = untracked(|| self.draft.get());
                Some(Subject::Meshes(chosen.ids, draft))
            }
            Page::Texture => texture(Some(first)),
            Page::Material => texture(
                library
                    .material(first)
                    .and_then(|m| library.image_named(m.source, &m.record.maps[flat.layer])),
            ),
            Page::Item | Page::Troop => Some(Subject::Outfit(outfit, mounted, action)),
        };
        let Some(subject) = subject else {
            return self.empty(if page == Page::Material {
                tr().state.no_texture
            } else {
                tr().state.no_dds
            });
        };
        let ticket = untracked(|| self.ticket.get()) + 1;
        self.ticket.set(ticket);
        self.loading.set(true);
        let stage = self.stage();
        if !keep {
            self.phase.set(0.);
            stage.update(|s| s.phase = 0.);
        }
        self.task(async move {
            let result = blocking(move || prepare(&library, subject)).await;
            if untracked(|| self.ticket.get()) != ticket {
                return;
            }
            let ready = match result {
                Ok(Ok(ready)) => ready,
                Ok(Err(e)) => return self.empty(&explain(&e)),
                Err(e) => return self.empty(&e.to_string()),
            };
            let warnings = ready
                .scene
                .warnings
                .iter()
                .map(|w| say(w))
                .collect::<Vec<_>>();
            stage.update(|s| {
                let pinned = untracked(|| self.pinned.with(Option::is_some))
                    && ready.scene.is_actor()
                    && s.actors.first().is_some_and(|a| a.scene.is_actor());
                let fresh = s.actors.is_empty();
                s.actors.truncate(usize::from(pinned));
                let mut scene = ready.scene;
                if page == Page::Mesh {
                    scene.orientation = s.orientation;
                }
                s.actors.push(Actor {
                    scene,
                    motions: ready.motions,
                });
                if !keep || fresh {
                    s.reframe = Some(angle);
                }
            });
            batch(|| {
                self.loading.set(false);
                self.warnings.set(warnings);
                if !ready.playback.actor || ready.playback.seconds == 0. {
                    self.play(false);
                }
                self.playback.set(ready.playback);
                self.hang(ready.rig);
                self.cut.set(ready.cut);
                self.flat.update(|f| f.shown = ready.shown);
                // 换成网格或贴图后，左侧固定的角色不再存在
                let paired = stage.read(|s| s.actors.len() == 2);
                if untracked(|| self.pinned.with(Option::is_some)) && !paired {
                    self.pinned.set(None);
                }
            });
        });
    }

    /// 换上新的骨架。同一副骨架上还没有写入的受击范围保留。
    fn hang(self, rig: Rig) {
        let same = untracked(|| {
            let old = self.rig.with(|r| (r.skeleton, r.known.clone()));
            old == (rig.skeleton, rig.known.clone())
        });
        if !same {
            let count = rig.capsules.len();
            self.bone.update(|b| *b = b.filter(|&b| b < count));
            self.rig.set(rig);
        }
    }

    /// 显示或收起骨骼。蒙皮网格会挂上骨架，镜头不变。
    pub fn toggle_bones(self) {
        let on = !untracked(|| self.rigged.get());
        batch(|| {
            self.rigged.set(on);
            if on {
                self.editing.set(false);
                self.focus_mode.set(false);
                self.details.set(true);
            }
        });
        if untracked(|| self.page.get()) == Page::Mesh {
            self.show(true);
        }
    }

    pub fn play(self, on: bool) {
        self.playing.set(on);
        self.stage().update(|s| s.playing = on);
    }

    /// 把当前角色固定在左侧，或取消对比。
    pub fn pin(self) {
        let pinned = untracked(|| self.pinned.with(Option::is_some));
        let name = untracked(|| self.title());
        self.pinned.set((!pinned).then_some(name));
        if pinned {
            self.stage().update(|s| {
                if s.actors.len() > 1 {
                    s.actors.remove(0);
                }
                s.reframe = Some(0.);
            });
        }
    }

    /// 当前记录的名称。
    pub fn title(&self) -> String {
        let (page, id) = (self.page.get(), self.selection.with(|s| s.current));
        self.library.with(|l| match (l, id) {
            (Some(c), Some(id)) => filter::name(c, page, id).unwrap_or_default(),
            _ => String::new(),
        })
    }

    pub fn frame(self, angle: f32) {
        self.angle.set(angle);
        self.stage().update(|s| s.reframe = Some(angle));
    }

    pub fn orient(self, orientation: Orientation) {
        self.stage().update(|s| {
            s.orientation = orientation;
            for actor in &mut s.actors {
                actor.scene.orientation = orientation;
            }
            s.reframe = Some(0.);
        });
    }
}

pub(super) fn overview(c: &Catalog) -> String {
    let s = &c.summary;
    (tr().state.overview)(
        s.archives.len(),
        s.mesh_count,
        s.item_count,
        s.troop_count,
        if s.game_found {
            tr().state.linked
        } else {
            tr().state.unlinked
        },
    )
}
