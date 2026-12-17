//! 動作與吃碰限制。
use crate::hand::with;
use crate::tiles::{rank, Counts, Tile, EAST, KINDS};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Pass,
    Win,
    Discard(Tile),
    /// 順子最小的牌。
    Chi(Tile),
    Pon,
    OpenKan,
    ConcealedKan(Tile),
    AddedKan(Tile),
}

/// 合法動作清單，固定大小以避免配置記憶體。
#[derive(Clone, Copy, Debug)]
pub struct ActionList {
    items: [Action; Self::CAPACITY],
    len: usize,
}

impl ActionList {
    // 17 種捨牌、17 種槓、胡、過，加上三種吃與碰槓，最多不超過 40
    const CAPACITY: usize = 40;

    pub(crate) fn new() -> Self {
        Self {
            items: [Action::Pass; Self::CAPACITY],
            len: 0,
        }
    }
    pub(crate) fn push(&mut self, action: Action) {
        self.items[self.len] = action;
        self.len += 1;
    }
}

impl std::ops::Deref for ActionList {
    type Target = [Action];
    fn deref(&self) -> &[Action] {
        &self.items[..self.len]
    }
}

/// 吃或碰時從手上拿出的牌。
pub(crate) fn used_tiles(claim: Action, tile: Tile) -> impl Iterator<Item = Tile> {
    let (first, step, size) = match claim {
        Action::Chi(start) => (start, 1, 3),
        Action::Pon => (tile, 0, 2),
        Action::OpenKan => (tile, 0, 3),
        _ => (tile, 0, 0),
    };
    let chi = matches!(claim, Action::Chi(_));
    (0..size)
        .map(move |i| first + i * step)
        .filter(move |&t| !chi || t != tile)
}

/// 吃碰 `tile` 後當下不能打的牌：同一張，以及順子的另一端。
pub fn swap_forbidden(claim: Action, tile: Tile) -> u64 {
    let same = 1u64 << tile;
    match claim {
        Action::Chi(start) if start == tile && rank(tile) <= 5 => same | 1 << (tile + 3),
        Action::Chi(start) if start + 2 == tile && rank(tile) >= 3 => same | 1 << (tile - 3),
        Action::Chi(_) | Action::Pon => same,
        _ => 0,
    }
}

/// 吃碰之後是否還有牌可以打。
pub fn can_discard_after(hand: &Counts, claim: Action, tile: Tile) -> bool {
    let forbidden = swap_forbidden(claim, tile);
    let rest = used_tiles(claim, tile).fold(*hand, |h, t| with(&h, t, -1));
    (0..KINDS).any(|t| rest[t] > 0 && forbidden >> t & 1 == 0)
}

/// 能吃 `tile` 的順子。
pub(crate) fn chi_starts(hand: &Counts, tile: Tile) -> impl Iterator<Item = Tile> + '_ {
    let back = if tile < EAST {
        rank(tile).min(2) as i8
    } else {
        -1
    };
    (0..=back)
        .map(move |b| tile - b as u8)
        .filter(move |&start| {
            rank(start) <= 6 && (start..start + 3).all(|t| t == tile || hand[t as usize] > 0)
        })
}
