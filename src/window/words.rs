/*
 * [INPUT]: 用户选定的语言，或系统语言
 * [OUTPUT]: 当前语言的界面文字
 * [POS]: 窗口全部文字的定义，译文在 words/ 下每种语言一份
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
mod en;
mod library;
mod zh;

pub use library::{explain, say};
use nsh_core::{prelude::*, storage::Storage};
use std::sync::atomic::{AtomicU8, Ordering};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Language {
    Chinese,
    English,
}

/// 记住用户在菜单里选定的语言，没有选过时跟随系统。
const KEY: &str = "language";
static CURRENT: AtomicU8 = AtomicU8::new(0);

impl Language {
    pub const ALL: [Self; 2] = [Self::Chinese, Self::English];

    /// 用这种语言写的名称，不随界面语言变化。
    pub fn name(self) -> &'static str {
        match self {
            Self::Chinese => "中文",
            Self::English => "English",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Chinese => "zh",
            Self::English => "en",
        }
    }

    /// 上次选定的语言。系统首选中文时默认中文，其余默认英文。
    pub fn remembered() -> Self {
        let chosen = Storage::get_item(KEY);
        let known = Self::ALL.into_iter();
        let mut known = known.filter(|l| Some(l.code()) == chosen.as_deref());
        known.next().unwrap_or_else(|| {
            let languages = untracked(locale_settings).languages;
            match languages.as_slice().first().map(|l| l.language()) {
                Some("zh") => Self::Chinese,
                _ => Self::English,
            }
        })
    }

    pub fn remember(self) {
        if let Err(e) = Storage::set_item(KEY, self.code()) {
            log::warn!("language not saved: {e}");
        }
    }

    /// 此后取得的文字都用这种语言。已经显示的部分由窗口重新建立。
    pub fn apply(self) {
        CURRENT.store(self as u8, Ordering::Relaxed);
    }
}

/// 当前语言的文字表。
pub fn tr() -> &'static Words {
    if CURRENT.load(Ordering::Relaxed) == Language::English as u8 {
        &en::WORDS
    } else {
        &zh::WORDS
    }
}

/// 一种语言的全部界面文字，按界面的位置分组。缺少任何一条都无法编译。
pub struct Words {
    pub common: Common,
    pub app: App,
    pub viewer: Viewer,
    pub command: Command,
    pub browser: Browser,
    pub filter: Filter,
    pub inspector: Inspector,
    pub mesh: Mesh,
    pub editor: Editor,
    pub transfer: Transfer,
    pub motions: Motions,
    pub kit: Kit,
    pub checks: Checks,
    pub agent: Agent,
    pub export: Export,
    pub state: State,
    pub creature: Creature,
    pub merge: Merge,
    pub bones: Bones,
    pub timeline: Timeline,
}

/// 多处共用的文字。
pub struct Common {
    pub label_width: f32,
    pub slot_width: f32,
    pub kind_width: f32,
    pub mesh: &'static str,
    pub material: &'static str,
    pub texture: &'static str,
    pub item: &'static str,
    pub troop: &'static str,
    pub module: &'static str,
    pub base: &'static str,
    pub all: &'static str,
    pub none: &'static str,
    pub search: &'static str,
    pub clear: &'static str,
    pub close: &'static str,
    pub cancel: &'static str,
    pub preview_changes: &'static str,
    pub package: &'static str,
    pub name: &'static str,
    pub shader: &'static str,
    pub flags: &'static str,
    pub specular: &'static str,
    pub slots: [&'static str; 5],
    pub other: &'static str,
    pub size: &'static str,
    pub play: &'static str,
    pub pause: &'static str,
    pub skeleton: &'static str,
    pub checking: &'static str,
    pub loose_file: &'static str,
    pub no_faction: &'static str,
    pub no_match: &'static str,
    pub not_found: fn(&str) -> String,
    pub exported: fn(&str) -> String,
}

/// 视口、时间轴、欢迎页和更新提示。
pub struct App {
    pub actions: [&'static str; 26],
    pub common_actions: &'static str,
    pub all_actions: &'static str,
    pub bind: &'static str,
    pub red: &'static str,
    pub green: &'static str,
    pub blue: &'static str,
    pub fit: &'static str,
    pub exact: &'static str,
    pub play_frames: &'static str,
    pub previous: &'static str,
    pub next: &'static str,
    pub frame: fn(usize, usize) -> String,
    pub levels: fn(u32) -> String,
    pub viewport: &'static str,
    pub loading: &'static str,
    pub toggle_play: &'static str,
    pub action: &'static str,
    pub variants: &'static str,
    pub variant: fn(usize) -> String,
    pub progress: &'static str,
    pub ride: &'static str,
    pub hand: &'static str,
    pub hand_auto: &'static str,
    pub hand_melee: &'static str,
    pub hand_ranged: &'static str,
    pub hand_none: &'static str,
    pub welcome: &'static str,
    pub welcome_hint: &'static str,
    pub open: &'static str,
    pub new_version: &'static str,
    pub new_version_body: fn(&str, &str, &str) -> String,
}

/// 顶栏、悬浮工具和更多菜单。
pub struct Viewer {
    pub overview: &'static str,
    pub edit: &'static str,
    pub agent: &'static str,
    pub language: &'static str,
    pub assets: &'static str,
    pub notices: fn(usize) -> String,
    pub notices_title: &'static str,
    pub copy_agent: &'static str,
    pub copy_agent_hint: &'static str,
    pub more: &'static str,
    pub standard: &'static str,
    pub helmet: &'static str,
    pub side_weapon: &'static str,
    pub front: &'static str,
    pub side: &'static str,
    pub back: &'static str,
    pub slant: &'static str,
    pub grid: &'static str,
    pub origin: &'static str,
    pub map: &'static str,
    pub clay: &'static str,
    pub wire: &'static str,
    pub unpin: &'static str,
    pub pin: &'static str,
    pub pin_hint: &'static str,
    pub actions: &'static str,
    pub angles: &'static str,
    pub reframe: &'static str,
    pub parts: fn(usize) -> String,
    pub focus: &'static str,
    pub details: &'static str,
}

/// 命令名称和它们的提示。
pub struct Command {
    pub copy: &'static str,
    pub copy_all: &'static str,
    pub cut: &'static str,
    pub paste: &'static str,
    pub duplicate: &'static str,
    pub rename: &'static str,
    pub delete: &'static str,
    pub edit_mesh: &'static str,
    pub edit_material: &'static str,
    pub kit: &'static str,
    pub motions: &'static str,
    pub new: &'static str,
    pub save_as: &'static str,
    pub new_material: &'static str,
    pub import_dds: &'static str,
    pub import_obj: &'static str,
    pub import_smd: &'static str,
    pub export_smd: &'static str,
    pub export_motion: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub open: &'static str,
    pub open_another: &'static str,
    pub relink: &'static str,
    pub reload: &'static str,
    pub export: &'static str,
    pub check: &'static str,
    pub agent: &'static str,
    pub pick_module: &'static str,
    pub pick_another: &'static str,
    pub cannot_open: &'static str,
    pub pick_game: &'static str,
    pub copied_cut: &'static str,
    pub copied_actions: &'static str,
    pub copied_all: &'static str,
    pub copied: &'static str,
    pub cannot_copy: &'static str,
    pub cannot_paste: &'static str,
    pub pick_file: fn(&str) -> String,
    pub no_ini: &'static str,
    pub file_menu: &'static str,
    pub edit_menu: &'static str,
    pub asset_menu: &'static str,
    pub window_menu: &'static str,
}

/// 左栏。
pub struct Browser {
    pub unregistered: &'static str,
    pub no_file: &'static str,
    pub list: &'static str,
    pub any_kind: &'static str,
    pub any_faction: &'static str,
    pub any_package: &'static str,
    pub search_mesh: &'static str,
    pub search_material: &'static str,
    pub search_texture: &'static str,
    pub search_item: &'static str,
    pub search_troop: &'static str,
    pub filter: &'static str,
    pub group: &'static str,
    pub lod: &'static str,
    pub whole: fn(usize) -> String,
    pub whole_hint: &'static str,
    pub clear_selection: &'static str,
}

/// 页面范围、物品类型和装备部位。
pub struct Filter {
    pub weapon: &'static str,
    pub armor: &'static str,
    pub soldier: &'static str,
    pub hero: &'static str,
    pub kinds: [&'static str; 21],
    pub head: &'static str,
    pub body: &'static str,
    pub hands: &'static str,
    pub feet: &'static str,
    pub melee: &'static str,
    pub ranged: &'static str,
    pub ammo: &'static str,
    pub shield: &'static str,
    pub horse: &'static str,
    pub face: &'static str,
    pub hair: &'static str,
    pub beard: &'static str,
    pub unassigned: &'static str,
}

/// 右栏的装备、兵种、材质和贴图。
pub struct Inspector {
    pub core: fn(&str) -> String,
    pub channels: &'static str,
    pub open_texture: &'static str,
    pub less: &'static str,
    pub extra: fn(usize) -> String,
    pub usage: &'static str,
    pub unused: &'static str,
    pub by_name: &'static str,
    pub reroll: &'static str,
    pub reroll_hint: &'static str,
    pub face_a: &'static str,
    pub face_b: &'static str,
    pub unknown_body: &'static str,
    pub reset: &'static str,
    pub man: &'static str,
    pub woman: &'static str,
    pub bare: &'static str,
    pub base_body: &'static str,
    pub denars: fn(i64) -> String,
    pub protection: &'static str,
    pub wearer: &'static str,
    pub body: &'static str,
    pub model_default: &'static str,
    pub model_inventory: &'static str,
    pub model_projectile: &'static str,
    pub model_carry: &'static str,
    pub model_other: &'static str,
    pub stocked_by: &'static str,
    pub empty: &'static str,
    pub stock: &'static str,
    pub all_items: &'static str,
    pub open_slot: fn(&str) -> String,
    pub open_item: &'static str,
    pub sure_hint: &'static str,
    pub upgrades: &'static str,
    pub kit: &'static str,
    pub kit_changed: &'static str,
    pub shown_meshes: &'static str,
    pub actual_file: &'static str,
    pub unmatched: &'static str,
    pub sequence: &'static str,
    pub frames: fn(usize) -> String,
    pub missing_frames: fn(&str) -> String,
}

/// 右栏的网格。
pub struct Mesh {
    pub original: &'static str,
    pub center: &'static str,
    pub min: &'static str,
    pub max: &'static str,
    pub packages: fn(usize) -> String,
    pub vertices: &'static str,
    pub triangles: &'static str,
    pub chosen: &'static str,
    pub materials: &'static str,
    pub points: fn(u32) -> String,
    pub bones: fn(u32) -> String,
    pub morphs: fn(u32) -> String,
    pub extent_all: &'static str,
    pub extent: &'static str,
    pub part: &'static str,
    pub isolate: &'static str,
    pub isolate_hint: &'static str,
    pub used_by: &'static str,
    pub level: fn(&str, usize) -> String,
    pub level_gone: fn(&str) -> String,
    pub precision: &'static str,
    pub undefined: fn(&str) -> String,
    pub same_name: &'static str,
    pub same_name_hint: &'static str,
    pub defined_in: &'static str,
}

/// 右栏的单包编辑。
pub struct Editor {
    pub assign: &'static str,
    pub retexture: &'static str,
    pub transform: &'static str,
    pub revert: &'static str,
    pub untouched: &'static str,
    pub need_name: &'static str,
    pub locked: &'static str,
    pub bad_numbers: &'static str,
    pub comparing: &'static str,
    pub stale: &'static str,
    pub unsaved: &'static str,
    pub only_revert: &'static str,
    pub writing: &'static str,
    pub saved: fn(&str, &str) -> String,
    pub revert_from: &'static str,
    pub current: fn(&str) -> String,
    pub kind: &'static str,
    pub revert_package: &'static str,
    pub new_name: &'static str,
    pub new_name_hint: &'static str,
    pub scale: &'static str,
    pub rotate: &'static str,
    pub angles: [&'static str; 3],
    pub offset: &'static str,
    pub offsets: [&'static str; 3],
    pub confirm_revert: &'static str,
    pub write: &'static str,
    pub extent: &'static str,
    pub extent_value: fn(&str, &str) -> String,
    pub impact: fn(usize, usize, usize) -> String,
}

/// 资源操作表单和变更预览。
pub struct Transfer {
    pub new: &'static str,
    pub save_as: &'static str,
    pub copy: &'static str,
    pub full: &'static str,
    pub cut: &'static str,
    pub action: &'static str,
    pub duplicate: &'static str,
    pub rename: &'static str,
    pub delete: &'static str,
    pub material: &'static str,
    pub update: &'static str,
    pub dds: &'static str,
    pub obj: &'static str,
    pub smd: &'static str,
    pub model: &'static str,
    pub acts: &'static str,
    pub bodies: &'static str,
    pub merge: &'static str,
    pub undo: &'static str,
    pub redo: &'static str,
    pub bad_flags: &'static str,
    pub bad_specular: &'static str,
    pub gloss: &'static str,
    pub from: fn(&str) -> String,
    pub many: fn(&str, usize) -> String,
    pub records_only: fn(&str) -> String,
    pub action_hint: &'static str,
    pub cut_hint: &'static str,
    pub target: &'static str,
    pub new_package: &'static str,
    pub package_name: &'static str,
    pub save_as_hint: &'static str,
    pub new_hint: &'static str,
    pub save_from: &'static str,
    pub name_hint: &'static str,
    pub format: &'static str,
    pub use_material: &'static str,
    pub obj_hint: &'static str,
    pub keep_material: &'static str,
    pub by_bones: &'static str,
    pub bring: &'static str,
    pub bring_none: &'static str,
    pub bring_items: &'static str,
    pub bring_troops: &'static str,
    pub bring_hint: &'static str,
    pub bring_whole: &'static str,
    pub replace: &'static str,
    pub replace_hint: &'static str,
    pub pick_source: &'static str,
    pub pick_source_title: &'static str,
    pub back: &'static str,
    pub confirm: &'static str,
    pub writing: &'static str,
    pub saved: fn(usize) -> String,
    pub nothing: &'static str,
    pub changes: fn(usize) -> String,
    pub source_line: fn(&str) -> String,
    pub target_line: fn(&str) -> String,
    pub items_line: fn(usize) -> String,
    pub source_mark: &'static str,
    pub more_files: fn(usize) -> String,
    pub mapping: fn(usize) -> String,
    pub more_rows: fn(usize) -> String,
    pub kind_mesh: &'static str,
    pub kind_material: &'static str,
    pub kind_texture: &'static str,
    pub kind_shader: &'static str,
    pub kind_animation: &'static str,
    pub kind_action: &'static str,
    pub kind_skeleton: &'static str,
    pub kind_race: &'static str,
    pub kind_item: &'static str,
    pub kind_bodies: &'static str,
    pub kind_troop: &'static str,
    pub kind_body: &'static str,
    pub kind_prop: &'static str,
    pub kind_other: &'static str,
    pub verb_reuse: &'static str,
    pub verb_insert: &'static str,
    pub verb_cut: &'static str,
    pub verb_delete: &'static str,
    pub verb_reference: &'static str,
    pub verb_update: &'static str,
    pub verb_rename: &'static str,
    pub verb_other: &'static str,
}

/// 动作迁移清单。
pub struct Motions {
    pub title: &'static str,
    pub search: &'static str,
    pub search_hint: &'static str,
    pub choose_all: &'static str,
    pub list: &'static str,
    pub hint: &'static str,
    pub copy: fn(usize) -> String,
}

/// 兵种装备迁移清单。
pub struct Kit {
    pub title: fn(&str) -> String,
    pub no_model: &'static str,
    pub worn: &'static str,
    pub spare: &'static str,
    pub all_worn: fn(usize) -> String,
    pub all_stock: fn(usize) -> String,
    pub hint: &'static str,
    pub copy: fn(usize) -> String,
}

/// 资源检查。
pub struct Checks {
    pub archive: &'static str,
    pub missing_mesh: &'static str,
    pub loadout: &'static str,
    pub helmet: &'static str,
    pub missing_dds: &'static str,
    pub missing_frame: &'static str,
    pub geometry: &'static str,
    pub animation: &'static str,
    pub texture: &'static str,
    pub role_default: &'static str,
    pub role_carry: &'static str,
    pub role_projectile: &'static str,
    pub role_inventory: &'static str,
    pub fix: fn(&str, &str) -> String,
    pub comma: &'static str,
    pub loading: &'static str,
    pub undefined_dds: &'static str,
    pub unresolved: &'static str,
    pub empty: &'static str,
    pub running: &'static str,
    pub took: fn(&str) -> String,
    pub shallow: &'static str,
    pub summary: fn(usize, usize, usize, usize, &str) -> String,
    pub hint: &'static str,
    pub result: &'static str,
    pub stop: &'static str,
    pub deep: &'static str,
    pub starting: &'static str,
    pub progress: fn(u64, u64) -> String,
}

/// 交给 Agent 的说明。
pub struct Agent {
    pub title: &'static str,
    pub meshes: fn(usize) -> String,
    pub skill: &'static str,
    pub heading: &'static str,
    pub context: &'static str,
    pub unavailable: &'static str,
    pub copied: fn(&str) -> String,
    pub about_text: &'static str,
    pub about_skill: &'static str,
    pub about_command: &'static str,
    pub selection: &'static str,
    pub command: &'static str,
    pub copy: &'static str,
    pub copied_part: &'static str,
}

/// 导出文件。
pub struct Export {
    pub cannot: &'static str,
    pub nothing: &'static str,
    pub png: &'static str,
    pub failed: &'static str,
    pub no_action: &'static str,
    pub smd: &'static str,
}

/// 读取和装配状态。
pub struct State {
    pub reading: &'static str,
    pub no_game: &'static str,
    pub failed: &'static str,
    pub choose_mesh: &'static str,
    pub no_texture: &'static str,
    pub no_dds: &'static str,
    pub overview: fn(usize, usize, usize, usize, &str) -> String,
    pub linked: &'static str,
    pub unlinked: &'static str,
}

/// 导入带骨骼的模型。
pub struct Creature {
    pub open: &'static str,
    pub reopen: &'static str,
    pub title: &'static str,
    pub kinds: &'static str,
    pub pick: &'static str,
    pub pick_again: fn(&str) -> String,
    pub target: &'static str,
    pub fresh: &'static str,
    pub replace: fn(&str) -> String,
    pub replace_hint: &'static str,
    pub name_hint: &'static str,
    pub new_archive: fn(&str) -> String,
    pub size: &'static str,
    pub size_keep: &'static str,
    pub size_height: &'static str,
    pub size_scale: &'static str,
    pub height: &'static str,
    pub scale: &'static str,
    pub turn: &'static str,
    pub turn_hint: &'static str,
    pub fps: &'static str,
    pub in_place: &'static str,
    pub in_place_hint: &'static str,
    pub reduce: &'static str,
    pub reduce_hint: &'static str,
    pub wide: &'static str,
    pub wide_hint: &'static str,
    pub race: &'static str,
    pub race_hint: &'static str,
    pub machine: &'static str,
    pub machine_hint: &'static str,
    pub parts: fn(usize, &str) -> String,
    pub no_clips_machine: &'static str,
    pub grips: &'static str,
    pub head: &'static str,
    pub left_hand: &'static str,
    pub right_hand: &'static str,
    pub auto: fn(&str) -> String,
    pub unknown: &'static str,
    pub facing: &'static str,
    pub turn_more: fn(f64) -> String,
    pub split: &'static str,
    pub mount: &'static str,
    pub mount_none: &'static str,
    pub mount_hint: &'static str,
    pub seat: &'static str,
    pub seat_auto: &'static str,
    pub checking: &'static str,
    pub summary: fn(usize, usize, &str) -> String,
    pub helpers: fn(usize) -> String,
    pub moved: fn(&str) -> String,
    pub to: &'static str,
    pub shapes: fn(&str) -> String,
    pub clip: &'static str,
    pub action: &'static str,
    pub length: &'static str,
    pub loops: &'static str,
    pub error: &'static str,
    pub length_value: fn(usize, f64) -> String,
    pub error_value: fn(f64) -> String,
    pub use_clip: fn(&str) -> String,
    pub name_of: fn(&str) -> String,
    pub no_clips: &'static str,
    pub needs_file: &'static str,
}

/// 内容包和 MOD 副本。
pub struct Merge {
    pub install: &'static str,
    pub make: &'static str,
    pub clone: &'static str,
    pub pick_pack: &'static str,
    pub not_pack: &'static str,
    pub cannot_install: &'static str,
    pub contents: fn(usize, usize) -> String,
    pub title: &'static str,
    pub troop: fn(&str, usize) -> String,
    pub version: &'static str,
    pub author: &'static str,
    pub license: &'static str,
    pub license_hint: &'static str,
    pub about: &'static str,
    pub write: &'static str,
    pub place: &'static str,
    pub writing: &'static str,
    pub written: fn(&str) -> String,
    pub clone_where: &'static str,
    pub cloning: &'static str,
    pub cloned: fn(&str) -> String,
    pub cannot_clone: &'static str,
}

/// 骨骼和受击范围。
pub struct Bones {
    pub show: &'static str,
    pub show_hint: &'static str,
    pub list: &'static str,
    pub count: fn(usize) -> String,
    pub none: &'static str,
    pub choose: &'static str,
    pub number: &'static str,
    pub parent: &'static str,
    pub root: &'static str,
    pub position: &'static str,
    pub position_hint: &'static str,
    pub weights: &'static str,
    pub body: &'static str,
    pub body_show: &'static str,
    pub body_none: &'static str,
    pub body_add: &'static str,
    pub body_remove: &'static str,
    pub from: &'static str,
    pub to: &'static str,
    pub radius: &'static str,
    pub axes_from: [&'static str; 3],
    pub axes_to: [&'static str; 3],
    pub body_hint: &'static str,
    pub from_base: &'static str,
    pub missing: &'static str,
    pub reset: &'static str,
}

/// 动作时间轴和区间编辑。
pub struct Timeline {
    pub edit: &'static str,
    pub edit_hint: &'static str,
    pub now: fn(i32, f32, f32) -> String,
    pub range: &'static str,
    pub start: &'static str,
    pub end: &'static str,
    pub seconds: &'static str,
    pub blend: &'static str,
    pub blend_hint: &'static str,
    pub cyclic: &'static str,
    pub sounds: [&'static str; 2],
    pub sound_hint: &'static str,
    pub events: &'static str,
    pub events_hint: &'static str,
    pub event_name: &'static str,
    pub add_event: fn(i32) -> String,
    pub event: fn(&str, i32) -> String,
    pub remove_event: fn(&str) -> String,
    pub whole: fn(&str, i32, i32) -> String,
    pub shared: fn(usize) -> String,
    pub fresh: &'static str,
    pub fresh_empty: &'static str,
    pub fresh_hint: &'static str,
    pub taken: fn(&str) -> String,
}
