//! 找出含有特定牌型或規則情境的對局。
use crate::rig::KINDS_TO_RIG;
use crate::simulate::{play_match, reproduce, HandId, Played};
use mahjong_engine::game::{Outcome, Phase};
use mahjong_engine::hand::waits;
use mahjong_engine::rules::TaiKind;
use serde::Serialize;

/// 最多找這麼多將（約 20 多局一將），避免請求停不下來。
const MAX_MATCHES: u32 = 4_000;
const MAX_RIGGED: u32 = 20_000;

#[derive(Serialize)]
pub struct Topic {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    /// 起手牌經過安排。
    pub rigged: bool,
}

type Test = fn(&Played) -> bool;

const SITUATIONS: [(&str, &str, Test); 4] = [
    ("interception", "截胡（兩家以上能胡）", is_interception),
    ("swap_limit", "吃碰後有不能打的牌", has_swap_limit),
    ("dealer_streak", "連二以上，莊家有輸贏", is_long_streak),
    ("exhausted", "流局", is_exhausted),
];

pub fn topics() -> Vec<Topic> {
    let situations = SITUATIONS.iter().map(|&(key, label, _)| Topic {
        key,
        label,
        group: "規則情境",
        rigged: false,
    });
    let kinds = TaiKind::ALL.into_iter().map(|kind| Topic {
        key: kind.key(),
        label: kind.label(),
        group: "台數",
        rigged: KINDS_TO_RIG.contains(&kind),
    });
    situations.chain(kinds).collect()
}

/// 從編號 `from` 開始找；找不到為 Ok(None)。
pub fn find(what: &str, from: u32) -> Result<Option<HandId>, String> {
    if let Some(&(_, _, test)) = SITUATIONS.iter().find(|s| s.0 == what) {
        return Ok(search_matches(from, test));
    }
    let kind = TaiKind::ALL
        .into_iter()
        .find(|k| k.key() == what)
        .ok_or_else(|| format!("不認得的牌型：{what}"))?;
    let test = |played: &Played| {
        let result = played.last().result().expect("對局必定打完");
        result.tai.get(kind) > 0
    };
    if !KINDS_TO_RIG.contains(&kind) {
        return Ok(search_matches(from, test));
    }
    for seed in from..from.saturating_add(MAX_RIGGED) {
        let id = HandId::Rig {
            what: what.into(),
            seed,
        };
        if test(&reproduce(&id)?) {
            return Ok(Some(id));
        }
    }
    Ok(None)
}

fn search_matches(from: u32, test: impl Fn(&Played) -> bool) -> Option<HandId> {
    (from..from.saturating_add(MAX_MATCHES)).find_map(|seed| {
        let hand = play_match(seed).position(|played| test(&played))? as u32;
        Some(HandId::Match { seed, hand })
    })
}

fn is_interception(played: &Played) -> bool {
    let game = played.last();
    let result = game.result().expect("對局必定打完");
    let (Outcome::Discard, Some(winner), Some(payer), Some(tile)) =
        (result.outcome, result.winner, result.payer, result.tile)
    else {
        return false;
    };
    (0..4)
        .filter(|&s| s != winner && s != payer)
        .any(|s| waits(game.hand(s), game.melds(s).len()) >> tile & 1 == 1)
}

fn has_swap_limit(played: &Played) -> bool {
    played.states().any(|game| match *game.phase() {
        Phase::Turn {
            seat, forbidden, ..
        } => {
            let hand = game.hand(seat as usize);
            (0..hand.len()).any(|t| hand[t] > 0 && forbidden >> t & 1 == 1)
        }
        _ => false,
    })
}

fn is_long_streak(played: &Played) -> bool {
    let dealer = played.before.dealer as usize;
    let result = played.last().result().expect("對局必定打完");
    played.before.streak >= 2 && result.payments[dealer] != 0
}

fn is_exhausted(played: &Played) -> bool {
    played.last().result().expect("對局必定打完").outcome == Outcome::Exhausted
}
