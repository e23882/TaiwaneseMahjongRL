//! 副露。
use crate::tiles::Tile;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeldKind {
    Chi,
    Pon,
    OpenKan,
    AddedKan,
    ConcealedKan,
}

/// 觀察別家暗槓時的牌種。
pub const HIDDEN: Tile = u8::MAX;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meld {
    pub kind: MeldKind,
    /// 刻子、槓子的牌，或順子最小的牌。
    pub tile: Tile,
}

impl Meld {
    pub fn is_concealed(&self) -> bool {
        self.kind == MeldKind::ConcealedKan
    }

    pub fn known_tile(&self) -> Option<Tile> {
        (self.tile != HIDDEN).then_some(self.tile)
    }

    pub fn tiles(&self) -> impl Iterator<Item = Tile> {
        let (step, size) = match self.kind {
            MeldKind::Chi => (1, 3),
            MeldKind::Pon => (0, 3),
            _ => (0, 4),
        };
        let first = self.tile;
        (0..if first == HIDDEN { 0 } else { size }).map(move |i| first + i * step)
    }
}
