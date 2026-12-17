//! 由編號重現對局。目前四家都是只求湊牌的 `greedy`。
use crate::rig;
use mahjong_engine::bots::greedy;
use mahjong_engine::claims::Action;
use mahjong_engine::features::action_from_index;
use mahjong_engine::game::Game;
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::Rules;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum HandId {
    /// 第 `seed` 將的第 `hand` 局。
    Match { seed: u32, hand: u32 },
    /// 安排過起手牌的單獨一局。
    Rig { what: String, seed: u32 },
}

/// 一局開始前的狀態，以及從頭到尾的每個狀態與造成它的動作。
#[derive(Clone)]
pub struct Played {
    pub before: Match,
    pub start: Game,
    pub steps: Vec<(Action, Game)>,
}

impl Played {
    /// 由發牌種子與動作編號重現一局；可以還沒打完。
    pub fn resume(before: Match, deal_seed: u64, actions: &[usize]) -> Result<Self, String> {
        let mut played = Self {
            before,
            start: before.deal(deal_seed),
            steps: Vec::with_capacity(actions.len()),
        };
        for &index in actions {
            let action = action_from_index(played.last(), index)
                .ok_or("紀錄與目前的規則不符，無法重現牌局")?;
            let game = played.last().apply(action)?;
            played.steps.push((action, game));
        }
        Ok(played)
    }

    pub fn last(&self) -> &Game {
        self.steps.last().map_or(&self.start, |s| &s.1)
    }

    /// 依序列出每個狀態，從開局起。
    pub fn states(&self) -> impl Iterator<Item = &Game> {
        std::iter::once(&self.start).chain(self.steps.iter().map(|s| &s.1))
    }

    pub fn after(&self) -> Match {
        let result = self.last().result().expect("對局必定打完");
        self.before
            .advance(result.payments, result.winner.map(|w| w as u8))
    }
}

/// 依序打完一將。
pub fn play_match(seed: u32) -> impl Iterator<Item = Played> {
    let mut table = Match::new(Rules::default(), (seed % 4) as u8);
    std::iter::from_fn(move || {
        if table.finished() {
            return None;
        }
        let hand_seed = mix(seed, table.hands_played);
        let played = play(table, table.deal(hand_seed), hand_seed);
        table = played.after();
        Some(played)
    })
}

pub fn reproduce(id: &HandId) -> Result<Played, String> {
    match id {
        HandId::Match { seed, hand } => play_match(*seed)
            .nth(*hand as usize)
            .ok_or_else(|| format!("第 {seed} 將沒有第 {} 局", hand + 1)),
        HandId::Rig { what, seed } => {
            let mut rng = fastrand::Rng::with_seed(mix(*seed, 0));
            let (before, wall) =
                rig::arrange(what, &mut rng).ok_or_else(|| format!("無法安排的牌型：{what}"))?;
            let start = Game::from_wall(before.rules, before.setup(), wall)?;
            Ok(play(before, start, mix(*seed, 1)))
        }
    }
}

fn play(before: Match, start: Game, seed: u64) -> Played {
    let mut rng = fastrand::Rng::with_seed(seed);
    let mut steps: Vec<(Action, Game)> = Vec::with_capacity(128);
    let mut game = start;
    while game.result().is_none() {
        let action = greedy(&game, &mut rng);
        game = game.apply(action).expect("玩家只會選合法動作");
        steps.push((action, game));
    }
    Played {
        before,
        start,
        steps,
    }
}

/// 把兩個編號混成分散的種子（SplitMix64）。
pub(crate) fn mix(seed: u32, index: u32) -> u64 {
    let z = ((seed as u64) << 32 | index as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
    let z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}
