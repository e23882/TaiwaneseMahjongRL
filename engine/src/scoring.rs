//! 台數與付點。同一類的台只算最大的一項，例如大三元不另計三元牌刻。
use crate::hand::{decompositions, waits, with, Decomposition, Group};
use crate::meld::{Meld, MeldKind};
use crate::rules::{Rules, TaiKind};
use crate::tiles::{is_honor, Counts, Tile, EAST, KINDS, MELDS_TO_WIN, RED};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WinSource {
    SelfDraw,
    /// 槓後補牌自摸。
    KanDraw,
    Discard,
    RobKan,
}

impl WinSource {
    pub fn is_self_draw(self) -> bool {
        matches!(self, Self::SelfDraw | Self::KanDraw)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct WinContext<'a> {
    /// 暗手，已包含胡的那張。
    pub hand: Counts,
    pub melds: &'a [Meld],
    /// 花牌遮罩：位元 0–3 春夏秋冬、4–7 梅蘭竹菊。
    pub flowers: u8,
    pub win_tile: Tile,
    pub source: WinSource,
    /// 牌牆最後一張。
    pub last_tile: bool,
    /// 第一次摸牌且還沒有人吃碰槓。
    pub first_turn: bool,
    /// 0 東（莊家）、1 南、2 西、3 北。
    pub seat_wind: u8,
    pub round_wind: u8,
}

/// 各項目的台數，不含莊家與連莊台。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TaiSheet {
    tai: [u8; TaiKind::COUNT],
}

impl TaiSheet {
    pub fn get(&self, kind: TaiKind) -> u8 {
        self.tai[kind as usize]
    }
    pub fn total(&self) -> i32 {
        self.tai.iter().map(|&t| t as i32).sum()
    }
    /// 有計台的項目。
    pub fn entries(&self) -> impl Iterator<Item = (TaiKind, u8)> + '_ {
        TaiKind::ALL
            .into_iter()
            .map(|k| (k, self.get(k)))
            .filter(|e| e.1 > 0)
    }
    /// 回傳多計 `times` 次某項目的新明細。
    pub(crate) fn plus(mut self, rules: &Rules, kind: TaiKind, times: usize) -> Self {
        self.tai[kind as usize] += rules.tai(kind) * times as u8;
        self
    }
    fn plus_if(self, rules: &Rules, kind: TaiKind, yes: bool) -> Self {
        self.plus(rules, kind, yes as usize)
    }
}

/// 取台數最高的拆法；不是胡牌則為 None。
pub fn score(ctx: &WinContext, rules: &Rules) -> Option<TaiSheet> {
    let common = circumstances(ctx, rules);
    decompositions(&ctx.hand, ctx.melds.len())
        .iter()
        .map(|shape| patterns(ctx, rules, shape, common))
        .max_by_key(TaiSheet::total)
}

/// 與拆法無關的台數。
fn circumstances(ctx: &WinContext, rules: &Rules) -> TaiSheet {
    use TaiKind::*;
    let self_draw = ctx.source.is_self_draw();
    let own_flowers = (ctx.flowers >> ctx.seat_wind & 1) + (ctx.flowers >> (ctx.seat_wind + 4) & 1);
    let sheet = TaiSheet::default()
        .plus(rules, Flower, own_flowers as usize)
        .plus_if(rules, RobKan, ctx.source == WinSource::RobKan)
        .plus_if(rules, KanDraw, ctx.source == WinSource::KanDraw)
        .plus_if(rules, LastDraw, self_draw && ctx.last_tile);
    let sheet = match flush(ctx) {
        Some(true) => sheet.plus(rules, FullFlush, 1),
        Some(false) => sheet.plus(rules, HalfFlush, 1),
        None => sheet,
    };
    if ctx.first_turn && self_draw {
        return sheet.plus(rules, if ctx.seat_wind == 0 { Heaven } else { Earth }, 1);
    }
    let concealed = ctx.melds.iter().all(Meld::is_concealed);
    let sheet = match (concealed, self_draw) {
        (true, true) => sheet.plus(rules, ConcealedSelfDraw, 1),
        (true, false) => sheet.plus(rules, Concealed, 1),
        (false, true) => sheet.plus(rules, SelfDraw, 1),
        (false, false) => sheet,
    };
    let all_open = ctx.melds.len() == MELDS_TO_WIN && !ctx.melds.iter().any(Meld::is_concealed);
    if all_open && !self_draw {
        return sheet.plus(rules, AllMelded, 1);
    }
    let before = with(&ctx.hand, ctx.win_tile, -1);
    let single = waits(&before, ctx.melds.len()).count_ones() == 1;
    sheet.plus_if(rules, SingleWait, single)
}

/// 清一色為 Some(true)、混一色為 Some(false)。
fn flush(ctx: &WinContext) -> Option<bool> {
    let held = (0..KINDS as Tile).filter(|&t| ctx.hand[t as usize] > 0);
    let (mut suits, mut honors) = ([false; 3], false);
    for tile in held.chain(ctx.melds.iter().map(|m| m.tile)) {
        if is_honor(tile) {
            honors = true;
        } else {
            suits[tile as usize / 9] = true;
        }
    }
    (suits.iter().filter(|&&s| s).count() == 1).then_some(!honors)
}

/// 依拆法而定的台數：刻子、暗刻、碰碰胡。
fn patterns(ctx: &WinContext, rules: &Rules, shape: &Decomposition, sheet: TaiSheet) -> TaiSheet {
    use TaiKind::*;
    let melded = ctx
        .melds
        .iter()
        .filter(|m| m.kind != MeldKind::Chi)
        .map(|m| m.tile);
    let in_hand = shape.groups.iter().filter_map(|g| match g {
        Group::Triplet(t) => Some(*t),
        Group::Run(_) => None,
    });
    let triplets = melded
        .chain(in_hand.clone())
        .fold(0u64, |mask, t| mask | 1 << t);
    let has = |tile: Tile| triplets >> tile & 1 == 1;

    // 胡別人的牌時，那張若只能算在刻子裡，該刻子就不是暗刻
    let in_run = shape
        .groups
        .iter()
        .any(|g| matches!(g, Group::Run(t) if (*t..t + 3).contains(&ctx.win_tile)));
    let opened =
        !ctx.source.is_self_draw() && !in_run && in_hand.clone().any(|t| t == ctx.win_tile);
    let kans = ctx.melds.iter().filter(|m| m.is_concealed()).count();
    let concealed = in_hand.count() + kans - opened as usize;

    let sheet = match concealed {
        3 => sheet.plus(rules, ThreeConcealed, 1),
        4 => sheet.plus(rules, FourConcealed, 1),
        5 => sheet.plus(rules, FiveConcealed, 1),
        _ => sheet,
    };
    let sheet = sheet.plus_if(
        rules,
        AllTriplets,
        triplets.count_ones() as usize == MELDS_TO_WIN,
    );

    let dragons = (RED..RED + 3).filter(|&t| has(t)).count();
    let sheet = match (dragons, shape.pair >= RED) {
        (3, _) => sheet.plus(rules, BigDragons, 1),
        (2, true) => sheet.plus(rules, SmallDragons, 1),
        _ => sheet.plus(rules, Dragon, dragons),
    };
    let winds = (EAST..RED).filter(|&t| has(t)).count();
    match (winds, (EAST..RED).contains(&shape.pair)) {
        (4, _) => sheet.plus(rules, BigWinds, 1),
        (3, true) => sheet.plus(rules, SmallWinds, 1),
        _ => sheet
            .plus_if(rules, RoundWind, has(EAST + ctx.round_wind))
            .plus_if(rules, SeatWind, has(EAST + ctx.seat_wind)),
    }
}

/// 四家的點數增減。`payer` 為 None 表示自摸，三家各付。
/// 莊家台只在莊家是贏家或付錢的人時計算。
pub fn payments(
    rules: &Rules,
    winner: usize,
    payer: Option<usize>,
    dealer: usize,
    streak: u32,
    hand_tai: i32,
) -> [i32; 4] {
    let mut points = [0; 4];
    for seat in (0..4).filter(|&s| s != winner && payer.is_none_or(|p| p == s)) {
        let extra = if winner == dealer || seat == dealer {
            rules.dealer_tai(streak)
        } else {
            0
        };
        let amount = rules.base + rules.per_tai * (hand_tai + extra);
        points[seat] -= amount;
        points[winner] += amount;
    }
    points
}
