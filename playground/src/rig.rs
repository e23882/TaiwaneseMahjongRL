//! 安排起手牌，讓極少自然出現的牌型可以看得到。只決定發到什麼牌，打牌過程不干預。
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::{Rules, TaiKind};
use mahjong_engine::tiles::{
    parse_tiles, Tile, COPIES, EAST, FLOWER_BASE, HAND_SIZE, KINDS, TILE_TOTAL,
};

pub const KINDS_TO_RIG: [TaiKind; 6] = [
    TaiKind::FiveConcealed,
    TaiKind::FullFlush,
    TaiKind::SmallWinds,
    TaiKind::BigWinds,
    TaiKind::Heaven,
    TaiKind::Earth,
];

type Wall = [Tile; TILE_TOTAL];

/// 回傳這局開始前的狀態與牌牆；`what` 不是可安排的牌型時為 None。
pub fn arrange(what: &str, rng: &mut fastrand::Rng) -> Option<(Match, Wall)> {
    let kind = KINDS_TO_RIG.into_iter().find(|k| k.key() == what)?;
    let table = Match::new(Rules::default(), rng.u8(0..4));
    // 座位以莊家起算；天胡必為莊家，地胡取莊家下家
    let (seat, dealt, first_draw) = match kind {
        TaiKind::Heaven | TaiKind::Earth => {
            let mut tiles = winning_hand(rng);
            rng.shuffle(&mut tiles);
            let last = tiles.pop();
            ((kind == TaiKind::Earth) as usize, tiles, last)
        }
        TaiKind::FiveConcealed => (rng.usize(0..4), triplets_and_pairs(rng), None),
        TaiKind::FullFlush => (rng.usize(0..4), one_suit(rng), None),
        _ => (
            rng.usize(0..4),
            parse_tiles("11122233344z").expect("固定牌面"),
            None,
        ),
    };
    Some((table, wall(seat, &dealt, first_draw, rng)))
}

fn wall(seat: usize, dealt: &[Tile], first_draw: Option<Tile>, rng: &mut fastrand::Rng) -> Wall {
    let mut rest: Vec<Tile> = (0..KINDS as Tile)
        .flat_map(|t| [t; COPIES as usize])
        .chain(FLOWER_BASE..FLOWER_BASE + 8)
        .collect();
    for tile in dealt.iter().chain(&first_draw) {
        let at = rest
            .iter()
            .position(|t| t == tile)
            .expect("安排的牌不可超過四張");
        rest.swap_remove(at);
    }
    rng.shuffle(&mut rest);
    let start = seat * HAND_SIZE;
    let draw_at = 4 * HAND_SIZE + seat;
    std::array::from_fn(|i| match first_draw {
        Some(tile) if i == draw_at => tile,
        _ if (start..start + dealt.len()).contains(&i) => dealt[i - start],
        _ => rest.pop().expect("牌數剛好用完"),
    })
}

/// 隨機的五組面子加一對眼。
fn winning_hand(rng: &mut fastrand::Rng) -> Vec<Tile> {
    loop {
        let mut tiles = vec![rng.u8(0..KINDS as u8); 2];
        for _ in 0..5 {
            if rng.u8(0..4) == 0 {
                tiles.extend([rng.u8(0..KINDS as u8); 3]);
            } else {
                let start = rng.u8(0..3) * 9 + rng.u8(0..7);
                tiles.extend([start, start + 1, start + 2]);
            }
        }
        if (0..KINDS as u8).all(|t| tiles.iter().filter(|&&x| x == t).count() <= COPIES as usize) {
            return tiles;
        }
    }
}

/// 四組刻子加兩對，自摸即五暗刻。
fn triplets_and_pairs(rng: &mut fastrand::Rng) -> Vec<Tile> {
    let mut kinds: Vec<Tile> = (0..KINDS as Tile).collect();
    rng.shuffle(&mut kinds);
    let triplets = kinds[..4].iter().flat_map(|&t| [t; 3]);
    triplets
        .chain(kinds[4..6].iter().flat_map(|&t| [t; 2]))
        .collect()
}

fn one_suit(rng: &mut fastrand::Rng) -> Vec<Tile> {
    let suit = rng.u8(0..EAST / 9) * 9;
    let mut pool: Vec<Tile> = (suit..suit + 9).flat_map(|t| [t; 4]).collect();
    rng.shuffle(&mut pool);
    pool.truncate(14);
    pool
}
