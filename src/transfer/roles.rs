/*
 * [INPUT]: 动作名和用户指定的用途
 * [OUTPUT]: 站、走、跑、攻击、受击、死亡、跳各用哪个动作，以及每个动作的标志
 * [POS]: 外来模型的动作表。优先级不是 0 的动作会让人物停在原地，所以站和走跑要用原版的标志
 * [PROTOCOL]: 变更时更新此头部，然后检查 AGENTS.md
 */
use std::collections::BTreeMap;

/// 用途和常见的动作名开头，靠前的优先。游戏内的 creatures 插件用同一张表。
const HINTS: [(&str, &[&str]); 7] = [
    ("stand", &["idle", "stand", "survey", "breath"]),
    ("walk", &["walk"]),
    ("run", &["run", "gallop", "sprint", "trot"]),
    (
        "attack",
        &["attack", "bite", "punch", "claw", "slash", "strike"],
    ),
    ("hit", &["hit", "hurt", "react", "damage"]),
    ("death", &["death", "die", "dead"]),
    ("jump", &["jump", "leap"]),
];

/// 引擎什么时候播放这个动作。
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Role {
    Stand,
    Move,
    Jump,
    Death,
    /// 引擎用它出手，优先级更高时引擎停在预备姿势，永远打不出去。
    Attack,
    /// 受击，播完就回到站或走。
    Hit,
    /// 只由脚本播放。
    Other,
}

impl Role {
    /// 动作头的 amf 标志。低 12 位是优先级，大于 0 时引擎不会用站和走跑打断它，人物也不移动。
    pub fn master(self, paced: bool) -> u32 {
        match self {
            // amf_client_prediction、amf_use_cycle_period
            Self::Move if paced => 0x0110_0000,
            Self::Stand | Self::Move => 0x0100_0000,
            // amf_play、amf_client_prediction、amf_priority_jump
            Self::Jump => 0x0300_0002,
            // amf_keep、amf_client_prediction、amf_priority_die
            Self::Death => 0x0500_005f,
            // amf_play、amf_use_weapon_speed、amf_priority_attack
            Self::Attack => 0x0220_000a,
            // amf_play、amf_priority_striked
            Self::Hit | Self::Other => 0x0200_0050,
        }
    }

    /// 没有说明是否循环时的取值，`looped` 是动画首尾相接。
    pub const fn cyclic(self, looped: bool) -> bool {
        match self {
            Self::Stand | Self::Move => true,
            Self::Jump | Self::Death | Self::Attack | Self::Hit => false,
            Self::Other => looped,
        }
    }
}

/// 动作名去掉生物名以后的部分。
fn plain<'a>(creature: &str, action: &'a str) -> &'a str {
    let rest = action.strip_prefix(creature).unwrap_or(action);
    rest.trim_start_matches('_')
}

/// 补全用途。`given` 是用户指定的，其余按名称猜，没有像站立的动作时用第一个。
pub(super) fn uses(
    creature: &str,
    actions: &[String],
    given: &BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let mut sorted: Vec<_> = actions.iter().collect();
    sorted.sort();
    let mut out = given.clone();
    for (wanted, words) in HINTS {
        let mut found = words.iter().flat_map(|word| {
            let named = move |a: &&&String| plain(creature, a).starts_with(word);
            sorted.iter().filter(named)
        });
        if let Some(action) = found.next() {
            out.entry(wanted.into())
                .or_insert_with(|| (*action).clone());
        }
    }
    if let Some(first) = sorted.first() {
        out.entry("stand".into())
            .or_insert_with(|| (*first).clone());
    }
    out
}

/// 一个动作的用途。同时用来站和走时按走处理。
pub(super) fn role(creature: &str, action: &str, uses: &BTreeMap<String, String>) -> Role {
    let used = |name: &str| uses.get(name).is_some_and(|a| a == action);
    let named = |name: &str| {
        let words = HINTS.iter().find(|h| h.0 == name).map_or(&[][..], |h| h.1);
        used(name) || words.iter().any(|w| plain(creature, action).starts_with(w))
    };
    if used("walk") || used("run") {
        Role::Move
    } else if used("stand") {
        Role::Stand
    } else if named("death") {
        Role::Death
    } else if used("jump") {
        Role::Jump
    } else if named("attack") {
        Role::Attack
    } else if named("hit") {
        Role::Hit
    } else {
        Role::Other
    }
}
