//! 手牌分析。`counts` 只放暗手，副露以組數表示。
use crate::tables::{tables, Costs};
use crate::tiles::{Counts, Tile, COPIES, EAST, KINDS, MELDS_TO_WIN};

/// 向聽數：-1 胡牌、0 聽牌。
pub fn shanten(counts: &Counts, open_melds: usize) -> i8 {
    let need = needed(open_melds);
    let t = tables();
    let mut best = *t.suit(&counts[0..9]);
    for costs in [t.suit(&counts[9..18]), t.suit(&counts[18..27])] {
        best = combine(&best, costs, need);
    }
    combine(&best, t.honor(&counts[27..34]), need)[need * 2 + 1] as i8 - 1
}

pub fn is_win(counts: &Counts, open_melds: usize) -> bool {
    shanten(counts, open_melds) < 0
}

/// 聽牌時能胡的牌（位元遮罩）；沒聽牌為 0。
pub fn waits(counts: &Counts, open_melds: usize) -> u64 {
    if shanten(counts, open_melds) != 0 {
        return 0;
    }
    (0..KINDS as Tile)
        .filter(|&tile| {
            let held = counts[tile as usize];
            held < COPIES && is_win(&with(counts, tile, 1), open_melds)
        })
        .fold(0, |mask, tile| mask | 1 << tile)
}

/// 回傳調整某張牌數量後的新手牌。
pub fn with(counts: &Counts, tile: Tile, change: i8) -> Counts {
    let mut next = *counts;
    next[tile as usize] = next[tile as usize]
        .checked_add_signed(change)
        .expect("手牌張數不可為負");
    next
}

fn needed(open_melds: usize) -> usize {
    MELDS_TO_WIN
        .checked_sub(open_melds)
        .expect("副露不可超過五組")
}

fn combine(a: &Costs, b: &Costs, need: usize) -> Costs {
    let mut out = [u8::MAX; 12];
    for total in 0..=need {
        for left in 0..=total {
            let (x, y) = (left * 2, (total - left) * 2);
            let plain = a[x] + b[y];
            let paired = (a[x + 1] + b[y]).min(a[x] + b[y + 1]);
            out[total * 2] = out[total * 2].min(plain);
            out[total * 2 + 1] = out[total * 2 + 1].min(paired);
        }
    }
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    Run(Tile),
    Triplet(Tile),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decomposition {
    pub pair: Tile,
    pub groups: Vec<Group>,
}

/// 胡牌的所有拆法；不是胡牌則為空。
pub fn decompositions(counts: &Counts, open_melds: usize) -> Vec<Decomposition> {
    let total: u8 = counts.iter().sum();
    if total as usize != needed(open_melds) * 3 + 2 {
        return Vec::new();
    }
    let mut found = Vec::new();
    for pair in (0..KINDS as Tile).filter(|&t| counts[t as usize] >= 2) {
        split(&with(counts, pair, -2), &mut Vec::new(), &mut |groups| {
            found.push(Decomposition {
                pair,
                groups: groups.to_vec(),
            })
        });
    }
    found
}

fn split(counts: &Counts, groups: &mut Vec<Group>, emit: &mut impl FnMut(&[Group])) {
    let Some(first) = counts.iter().position(|&c| c > 0) else {
        return emit(groups);
    };
    let tile = first as Tile;
    if counts[first] >= 3 {
        groups.push(Group::Triplet(tile));
        split(&with(counts, tile, -3), groups, emit);
        groups.pop();
    }
    if tile < EAST && tile % 9 <= 6 && counts[first + 1] > 0 && counts[first + 2] > 0 {
        let rest = with(&with(&with(counts, tile, -1), tile + 1, -1), tile + 2, -1);
        groups.push(Group::Run(tile));
        split(&rest, groups, emit);
        groups.pop();
    }
}
