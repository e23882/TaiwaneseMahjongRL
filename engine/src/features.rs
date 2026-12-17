//! 把局面轉成神經網路的輸入。
//!
//! `encode` 只用該玩家合法看得到的資訊，以及能由規則算出的事實（向聽數、有效進張等）。
//! `encode_oracle` 含別家手牌，只給訓練時評分用，不影響出牌。
use crate::claims::{used_tiles, Action};
use crate::game::{Game, Phase};
use crate::hand::{shanten, waits, with};
use crate::meld::MeldKind;
use crate::tiles::{Counts, Tile, COPIES, EAST, KINDS};

/// 每個平面有 34 格，對應各牌種；數值 0–100 代表 0–1。
pub const PLANES: usize = 16 + 4 * SEAT_PLANES;
pub const SCALARS: usize = 33;
pub const ORACLE_PLANES: usize = 18;
pub const ORACLE_SCALARS: usize = 6;
const SEAT_PLANES: usize = 6;
const ON: u8 = 100;

// 動作編號：0–33 打牌、34–67 暗槓或加槓，之後依序為下列各項
pub const ACTIONS: usize = 75;
const KAN: usize = 34;
const CHI: usize = 68;
const PON: usize = 71;
const OPEN_KAN: usize = 72;
const WIN: usize = 73;
const PASS: usize = 74;

fn offered(game: &Game) -> Option<Tile> {
    match *game.phase() {
        Phase::Claim { tile, .. } => Some(tile),
        _ => None,
    }
}

pub fn action_index(game: &Game, action: Action) -> usize {
    match action {
        Action::Discard(t) => t as usize,
        Action::ConcealedKan(t) | Action::AddedKan(t) => KAN + t as usize,
        Action::Chi(start) => CHI + (offered(game).expect("吃牌時必有別家的牌") - start) as usize,
        Action::Pon => PON,
        Action::OpenKan => OPEN_KAN,
        Action::Win => WIN,
        Action::Pass => PASS,
    }
}

/// 編號不是目前的合法動作時為 None。
pub fn action_from_index(game: &Game, index: usize) -> Option<Action> {
    let legal = game.legal_actions();
    let found = legal.iter().find(|&&a| action_index(game, a) == index);
    found.copied()
}

pub fn encode_mask(game: &Game, mask: &mut [bool]) {
    assert_eq!(mask.len(), ACTIONS);
    mask.fill(false);
    for &action in game.legal_actions().iter() {
        mask[action_index(game, action)] = true;
    }
}

struct Planes<'a>(&'a mut [u8]);

impl Planes<'_> {
    fn set(&mut self, plane: usize, tile: Tile, value: u8) {
        self.0[plane * KINDS + tile as usize] = value;
    }
    /// 張數達到 1、2、3、4 張各用一個平面。
    fn counts(&mut self, plane: usize, counts: &Counts) {
        for (tile, &count) in counts.iter().enumerate() {
            for level in 0..count.min(COPIES) as usize {
                self.set(plane + level, tile as Tile, ON);
            }
        }
    }
    fn mask(&mut self, plane: usize, mask: u64) {
        (0..KINDS as Tile)
            .filter(|t| mask >> t & 1 == 1)
            .for_each(|t| self.set(plane, t, ON));
    }
}

/// 從輪到的玩家角度編碼。
pub fn encode(game: &Game, planes: &mut [u8], scalars: &mut [f32]) {
    assert_eq!((planes.len(), scalars.len()), (PLANES * KINDS, SCALARS));
    planes.fill(0);
    let seen = game.observe(game.actor().expect("牌局進行中才能編碼"));
    let mut p = Planes(planes);
    let offered = seen.offered.map(|d| d.tile);
    p.counts(0, &seen.hand);
    if let Some(tile) = seen.drawn {
        p.set(4, tile, ON);
    }
    if let Some(tile) = offered {
        p.set(5, tile, ON);
    }
    p.set(6, EAST + seen.round_wind, ON);
    p.set(7, EAST + seen.seat_wind(), ON);

    let mut left = [COPIES; KINDS];
    let mut take = |tile: Tile| left[tile as usize] -= 1;
    for (tile, &count) in seen.hand.iter().enumerate() {
        (0..count).for_each(|_| take(tile as Tile));
    }
    let total = seen.discards.len();
    for seat in 0..4 {
        let base = 16 + seat * SEAT_PLANES;
        let mut melded = [0u8; KINDS];
        for meld in &seen.melds[seat] {
            for tile in meld.tiles() {
                melded[tile as usize] += 1;
                take(tile);
            }
            if let (true, Some(tile)) = (meld.kind != MeldKind::Chi, meld.known_tile()) {
                p.set(base + 1, tile, ON);
            }
        }
        for (tile, &count) in melded.iter().enumerate() {
            p.set(base, tile as Tile, count * 25);
        }
        let mut thrown = [0u8; KINDS];
        let mut last = 0;
        for (i, d) in seen.discards.iter().enumerate() {
            if d.seat as usize != seat {
                continue;
            }
            last = i + 1;
            thrown[d.tile as usize] += 1;
            p.set(base + 2, d.tile, thrown[d.tile as usize] * 25);
            p.set(base + 3, d.tile, ((i + 1) * 100 / total) as u8);
            if d.claimed {
                p.set(base + 4, d.tile, ON);
            } else {
                take(d.tile);
            }
        }
        // 這家上次出牌後，別人打過而他沒有胡的牌；還在等回應的那張不算
        let settled = total - (offered.is_some() && !is_rob(game)) as usize;
        if seat != 0 && last < settled {
            for d in &seen.discards[last..settled] {
                p.set(base + 5, d.tile, ON);
            }
        }
    }
    if let (Some(tile), true) = (offered, is_rob(game)) {
        take(tile);
    }
    p.counts(8, &left);

    let melds = seen.melds[0].len();
    let level = if seen.hand.iter().sum::<u8>() % 3 == 2 {
        discard_facts(&mut p, &seen.hand, melds, &left)
    } else {
        let level = shanten(&seen.hand, melds);
        p.mask(14, useful(&seen.hand, melds, level));
        p.mask(15, waits(&seen.hand, melds));
        level
    };

    let mut out = Writer(scalars, 0);
    out.put(level as f32 / 8.0);
    out.put(seen.draws_left as f32 / 64.0);
    out.put(seen.streak as f32 / 20.0);
    out.one_hot(seen.dealer as usize, 4);
    out.one_hot(seen.round_wind as usize, 4);
    seen.melds
        .iter()
        .for_each(|m| out.put(m.len() as f32 / 5.0));
    for melds in &seen.melds[1..] {
        out.put(melds.iter().filter(|m| m.is_concealed()).count() as f32);
    }
    seen.flowers
        .iter()
        .for_each(|f| out.put(f.count_ones() as f32 / 8.0));
    let own = 0b1_0001u8 << seen.seat_wind();
    out.put((seen.flowers[0] & own).count_ones() as f32 / 2.0);
    out.put(seen.locked as u8 as f32);
    out.put(offered.is_some() as u8 as f32);
    out.put(is_rob(game) as u8 as f32);
    // 現在胡牌的台數
    let win = game
        .apply(Action::Win)
        .ok()
        .and_then(|g| g.result().copied());
    out.put(win.is_some() as u8 as f32);
    out.put(win.map_or(0.0, |r| r.tai.total() as f32 / 20.0));
    for index in CHI..=OPEN_KAN {
        let after = action_from_index(game, index).map(|claim| {
            let tile = offered.expect("吃碰時必有別家的牌");
            let rest = used_tiles(claim, tile).fold(seen.hand, |h, t| with(&h, t, -1));
            shanten(&rest, melds + 1)
        });
        // 1 表示向聽數前進
        out.put(after.map_or(0.0, |after| (level - after) as f32));
    }
    assert_eq!(out.1, SCALARS);
}

struct Writer<'a>(&'a mut [f32], usize);

impl Writer<'_> {
    fn put(&mut self, value: f32) {
        self.0[self.1] = value;
        self.1 += 1;
    }
    fn one_hot(&mut self, index: usize, size: usize) {
        (0..size).for_each(|i| self.put((i == index) as u8 as f32));
    }
}

fn is_rob(game: &Game) -> bool {
    matches!(game.phase(), Phase::Claim { rob: true, .. })
}

/// 摸到後向聽數會下降的牌。
fn useful(hand: &Counts, melds: usize, level: i8) -> u64 {
    (0..KINDS as Tile)
        .filter(|&t| hand[t as usize] < COPIES && shanten(&with(hand, t, 1), melds) < level)
        .fold(0, |mask, t| mask | 1 << t)
}

/// 標出打掉後向聽數最低的牌，以及之後的有效進張數；回傳該向聽數。
fn discard_facts(p: &mut Planes, hand: &Counts, melds: usize, left: &Counts) -> i8 {
    let held = || (0..KINDS as Tile).filter(|&t| hand[t as usize] > 0);
    let after: [i8; KINDS] = std::array::from_fn(|t| {
        if hand[t] > 0 {
            shanten(&with(hand, t as Tile, -1), melds)
        } else {
            i8::MAX
        }
    });
    let best = held()
        .map(|t| after[t as usize])
        .min()
        .expect("手上一定有牌");
    for tile in held().filter(|&t| after[t as usize] == best) {
        let mask = useful(&with(hand, tile, -1), melds, best);
        let count: u32 = (0..KINDS)
            .filter(|t| mask >> t & 1 == 1)
            .map(|t| left[t] as u32)
            .sum();
        p.set(12, tile, ON);
        p.set(13, tile, (count * 2).min(100) as u8);
    }
    best
}

/// 別家的暗手、聽牌與暗槓。依下家、對家、上家排列。
pub fn encode_oracle(game: &Game, planes: &mut [u8], scalars: &mut [f32]) {
    assert_eq!(
        (planes.len(), scalars.len()),
        (ORACLE_PLANES * KINDS, ORACLE_SCALARS)
    );
    planes.fill(0);
    let actor = game.actor().expect("牌局進行中才能編碼");
    let mut p = Planes(planes);
    for other in 0..3 {
        let seat = (actor + 1 + other) % 4;
        let (hand, melds) = (game.hand(seat), game.melds(seat));
        let base = other * 6;
        p.counts(base, hand);
        p.mask(base + 4, game.waits(seat));
        for meld in melds.iter().filter(|m| m.is_concealed()) {
            p.set(base + 5, meld.tile, ON);
        }
        scalars[other] = shanten(hand, melds.len()) as f32 / 8.0;
        scalars[3 + other] = game.is_locked(seat) as u8 as f32;
    }
}
