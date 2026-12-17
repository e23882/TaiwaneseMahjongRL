//! 檢查引擎用的簡單玩家，不參與訓練。
use crate::claims::{used_tiles, Action};
use crate::game::{Game, Phase};
use crate::hand::{shanten, with};

pub fn random(game: &Game, rng: &mut fastrand::Rng) -> Action {
    let legal = game.legal_actions();
    legal[rng.usize(..legal.len())]
}

/// 能胡就胡，其餘只求降低向聽數，同分隨機。
pub fn greedy(game: &Game, rng: &mut fastrand::Rng) -> Action {
    let legal = game.legal_actions();
    if legal.contains(&Action::Win) {
        return Action::Win;
    }
    let seat = game.actor().expect("牌局已結束");
    let (hand, melds) = (game.hand(seat), game.melds(seat).len());
    let value = |action: Action| -> i8 {
        match (action, game.phase()) {
            (Action::Discard(t), _) => shanten(&with(hand, t, -1), melds),
            (Action::ConcealedKan(t), _) => shanten(&with(hand, t, -4), melds + 1),
            (Action::AddedKan(t), _) => shanten(&with(hand, t, -1), melds),
            (Action::Chi(_) | Action::Pon | Action::OpenKan, Phase::Claim { tile, .. }) => shanten(
                &used_tiles(action, *tile).fold(*hand, |h, t| with(&h, t, -1)),
                melds + 1,
            ),
            _ => shanten(hand, melds),
        }
    };
    let best = legal
        .iter()
        .map(|&a| value(a))
        .min()
        .expect("一定有合法動作");
    let ties: Vec<_> = legal
        .iter()
        .copied()
        .filter(|&a| value(a) == best)
        .collect();
    // 沒有進展就不吃碰
    if ties.contains(&Action::Pass) {
        return Action::Pass;
    }
    ties[rng.usize(..ties.len())]
}
