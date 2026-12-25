/*
 * [INPUT]: 用户选择的 MOD、页面、筛选条件、试穿改动与尚未写入的修改
 * [OUTPUT]: 列表行、当前选择与装配好的舞台
 * [POS]: 界面状态，后台读取资源并丢弃过期结果
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use super::{
    dialogs::Dialog,
    filter::{self, Filter, Page, Scope},
    selection::{Families, Selection},
    stage::{Actor, Motions, Stage},
};
use crate::{
    Catalog, Entry, Material,
    resources::Info,
    viewport::{Channel, Draft, Orientation, Scene},
    warband::Selection as Outfit,
};
use nsh_core::prelude::*;
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, sync::Arc};

struct Loaded {
    catalog: Catalog,
    families: Families,
    /// 按编号排列的材质，列表逐行读取时不必重新排序。
    materials: Vec<Entry<Material>>,
}

/// 打开的 MOD，克隆只增加引用。
#[derive(Clone)]
pub struct Library(Arc<Loaded>);

impl Library {
    fn new(catalog: Catalog) -> Self {
        let families = Families::new(catalog.mesh_families());
        let materials = catalog.materials().cloned().collect();
        Self(Arc::new(Loaded {
            catalog,
            families,
            materials,
        }))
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
    /// 正在读取 MOD，期间不接受新的写入。
    pub opening: Signal<bool>,
    /// 正在装配视口内容。
    pub loading: Signal<bool>,
    pub status: Signal<String>,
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
    Texture(usize, Channel),
    Outfit(Outfit, bool, Option<(String, Option<usize>)>),
}

struct Ready {
    scene: Scene,
    motions: Motions,
    playback: Playback,
    shown: Option<(usize, Info)>,
}

fn prepare(c: &Catalog, subject: Subject) -> anyhow::Result<Ready> {
    let still = |scene| Ready {
        scene,
        motions: (None, None),
        playback: Playback::default(),
        shown: None,
    };
    let (outfit, mounted, action) = match subject {
        Subject::Meshes(ids, draft) => return Ok(still(c.mesh_scene_with(&ids, &draft)?)),
        Subject::Texture(id, channel) => {
            return Ok(Ready {
                shown: Some((id, c.image_info(id, None)?)),
                ..still(c.texture_scene(id, channel)?)
            });
        }
        Subject::Outfit(outfit, mounted, action) => (outfit, mounted, action),
    };
    let mut scene = c.outfit_scene(&outfit, mounted)?;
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
    Ok(Ready {
        scene,
        motions,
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
    pub fn new(stage: Stage) -> Self {
        Self {
            library: signal(None),
            opening: signal(false),
            loading: signal(false),
            status: signal("选择含 module.ini 的 MOD 目录".to_owned()),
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
            pinned: signal(None),
            picked: signal(None),
            flat: signal(Flat::default()),
            dialog: signal(None),
            editing: signal(false),
            reveal: signal(None),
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

    pub fn stage(&self) -> Stage {
        self.stage.get()
    }

    pub fn current(self) -> Option<Library> {
        untracked(|| self.library.get())
    }

    pub fn open(self, module: PathBuf, game: Option<PathBuf>, view: Option<Value>) {
        self.load(module, game, view, "", |_| {});
    }

    /// 换用另一个本体目录。
    pub fn relink(self, game: PathBuf) {
        if let Some(module) = untracked(|| self.folders.get()).0 {
            self.load(module, Some(game), None, "", |_| {});
        }
    }

    /// 重新扫描并恢复当前选择，完成后运行 `then`。`note` 替代状态栏的汇总。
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
        self.status.set("正在读取资源…".into());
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
                        self.status.set(if note.is_empty() {
                            overview(&library)
                        } else {
                            note
                        });
                        self.folders.set((Some(module), game));
                        self.arrange(library.clone(), view.as_ref(), selection);
                    });
                    return then(&library);
                }
                Ok(Err(e)) => format!("{e:#}"),
                Err(e) => e.to_string(),
            };
            self.status.set(before);
            self.dialog.set(Some(Dialog::notice("读取失败", error)));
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

    /// 记住当前页的筛选和选择。
    fn leave(self) {
        let (page, memory) = untracked(|| {
            let memory = Memory {
                filter: self.filter.get(),
                selection: self.selection.get(),
            };
            (self.page.get(), memory)
        });
        if memory.selection.current.is_some() {
            self.memory.update(|m| drop(m.insert(page, memory)));
        }
    }

    /// 切换页面。给出编号时定位到该记录，否则回到这一页上次的位置。
    pub fn go(self, page: Page, id: Option<usize>) {
        let Some(c) = self.current() else { return };
        let id = id.filter(|&id| filter::exists(&c, page, id));
        batch(|| {
            self.leave();
            self.editing.set(false);
            self.page.set(page);
            if page.is_asset() {
                self.asset.set(page);
            }
            let prior = untracked(|| self.memory.with(|m| m.get(&page).cloned()));
            let filter = match id {
                Some(id) => Filter::showing(&c, page, id),
                None => prior
                    .as_ref()
                    .map_or_else(|| Filter::starting(&c, page), |m| m.filter.clone()),
            };
            self.filter.set(filter);
            self.refresh();
            let rows = untracked(|| self.rows.get());
            let back = prior.map(|m| m.selection).filter(|s| {
                id.is_none() && (s.explicit || s.current.is_some_and(|c| rows.contains(&c)))
            });
            match (id, back) {
                (Some(id), _) => self.choose(Selection::preview(id), false),
                (None, Some(chosen)) => self.choose(chosen, false),
                (None, None) => self.first(),
            }
            self.reveal_current();
        });
    }

    /// 修改筛选条件。手动选中的网格保留，其余跟随首条结果。
    pub fn narrow(self, change: impl FnOnce(&mut Filter)) {
        batch(|| {
            self.filter.update(change);
            self.refresh();
            let page = untracked(|| self.page.get());
            if page != Page::Mesh || !untracked(|| self.selection.with(|s| s.explicit)) {
                self.first();
                self.reveal.set(Some(0));
            }
        });
    }

    fn refresh(self) {
        let rows = untracked(|| {
            self.library.with(|l| {
                l.as_ref()
                    .map_or(vec![], |c| self.filter.with(|f| f.rows(c, self.page.get())))
            })
        });
        self.rows.set(rows);
    }

    fn first(self) {
        match untracked(|| self.rows.with(|r| r.first().copied())) {
            Some(id) => self.choose(Selection::preview(id), false),
            None => self.choose(Selection::default(), false),
        }
    }

    fn reveal_current(self) {
        let at = untracked(|| {
            let id = self.selection.with(|s| s.current)?;
            self.rows.with(|r| r.iter().position(|&i| i == id))
        });
        if at.is_some() {
            self.reveal.set(at);
        }
    }

    /// 点击列表中的一行。
    pub fn click(self, id: usize, shift: bool, add: bool) {
        let mesh = untracked(|| self.page.get()) == Page::Mesh;
        let (before, rows) = untracked(|| (self.selection.get(), self.rows.get()));
        let next = if mesh {
            before.clicked(id, &rows, shift, add)
        } else {
            Selection::single(id)
        };
        if next.ids == before.ids && next.current == before.current {
            return self.selection.set(next);
        }
        self.choose(next, false);
    }

    /// 上下移动当前行。
    pub fn step(self, by: isize, extend: bool) {
        let next = untracked(|| {
            let current = self.selection.with(|s| s.current)?;
            self.rows.with(|rows| {
                let at = rows.iter().position(|&i| i == current)?;
                rows.get(at.checked_add_signed(by)?).copied()
            })
        });
        let Some(id) = next else { return };
        if extend {
            self.click(id, true, false);
        } else {
            self.choose(Selection::preview(id), false);
        }
        self.reveal_current();
    }

    /// 选中同包同精度的全部分件。
    pub fn group(self) {
        let ids = self.current().and_then(|c| {
            let chosen = untracked(|| self.selection.get());
            let place = c.families().place(&chosen)?;
            let ids = place.level.parts.iter().map(|p| p.1).collect::<Vec<_>>();
            (ids.len() > 1 && !place.whole).then_some((ids, chosen.current?))
        });
        if let Some((ids, current)) = ids {
            self.choose(Selection::of(ids, current), false);
            self.uncover();
        }
    }

    /// 只保留属性栏正在显示的一件。
    pub fn isolate(self) {
        if let Some(id) = untracked(|| self.selection.with(|s| s.current)) {
            self.choose(Selection::single(id), false);
        }
    }

    /// 清空手动选择。
    pub fn clear(self) {
        self.choose(Selection::default(), false);
    }

    /// 换看同一模型的另一精度，镜头不变。
    pub fn level(self, index: usize) {
        let next = self.current().and_then(|c| {
            let chosen = untracked(|| self.selection.get());
            let place = c.families().place(&chosen)?;
            c.families()
                .at_level(&chosen, place.family.levels.get(index)?)
        });
        if let Some(next) = next {
            self.choose(next, true);
            self.uncover();
        }
    }

    /// 选中的网格被筛掉时放宽筛选条件。
    fn uncover(self) {
        let Some(c) = self.current() else { return };
        let (chosen, rows) = untracked(|| (self.selection.get(), self.rows.get()));
        let Some(current) = chosen.current else {
            return;
        };
        if chosen.ids.iter().any(|id| !rows.contains(id)) {
            let entry = &c.meshes[current];
            let family = c.families().place(&chosen);
            self.filter.update(|f| {
                f.lod |= chosen
                    .ids
                    .iter()
                    .any(|&i| filter::is_lod(&c.meshes[i].record.name));
                if !f.query.is_empty() {
                    f.query = family.map_or(entry.record.name.clone(), |p| p.family.name.clone());
                }
                if !f.keeps_source(&c, entry.source) {
                    (f.scope, f.group) = (Scope::All, None);
                }
            });
            self.refresh();
        }
        self.reveal_current();
    }

    /// 切换属性栏显示的分件。
    pub fn focus(self, id: usize) {
        if untracked(|| self.selection.with(|s| s.ids.contains(&id))) {
            self.selection.update(|s| s.focus(id));
            self.reveal_current();
        }
    }

    fn choose(self, next: Selection, keep: bool) {
        let page = untracked(|| self.page.get());
        let outfit = next.current.map(|id| self.wear(page, id));
        batch(|| {
            self.editing.set(false);
            self.draft.set(Draft::default());
            self.selection.set(next);
            self.picked.set(None);
            self.outfit.set(outfit.unwrap_or_default());
            self.mounted.set(false);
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

    fn wear(self, page: Page, id: usize) -> Outfit {
        let mut outfit = Outfit {
            hand: "auto".into(),
            ..Default::default()
        };
        match (page, self.current()) {
            (Page::Troop, _) => outfit.troop = Some(id),
            (Page::Item, Some(c)) => {
                outfit.item = Some(id);
                // 默认由携带该物品并穿着身体装备的兵种试穿
                let bare = c.roster.items[id].slot == "other";
                outfit.bare = Some(bare);
                let dressed = |i: &usize| c.roster.items.get(*i).is_some_and(|i| i.slot == "body");
                let carrier = c
                    .roster
                    .troops
                    .iter()
                    .find(|t| t.inventory.contains(&id) && t.inventory.iter().any(dressed));
                outfit.wearer = carrier.filter(|_| !bare).map(|t| t.index);
            }
            _ => {}
        }
        outfit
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
                "没有匹配结果"
            } else {
                "请选择网格"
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
                "这个材质没有可显示的贴图"
            } else {
                "未匹配到 DDS 文件"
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
                Ok(Err(e)) => return self.empty(&format!("{e:#}")),
                Err(e) => return self.empty(&e.to_string()),
            };
            let warnings = ready.scene.warnings.clone();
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
                self.flat.update(|f| f.shown = ready.shown);
                // 换成网格或贴图后，左侧固定的角色不再存在
                let paired = stage.read(|s| s.actors.len() == 2);
                if untracked(|| self.pinned.with(Option::is_some)) && !paired {
                    self.pinned.set(None);
                }
            });
        });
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

fn overview(c: &Catalog) -> String {
    let s = &c.summary;
    format!(
        "{} BRF　·　{} 网格　·　{} 物品　·　{} 兵种　·　{}",
        s.archives.len(),
        s.mesh_count,
        s.item_count,
        s.troop_count,
        if s.game_found {
            "已关联本体"
        } else {
            "未关联本体，请选本体目录"
        }
    )
}
