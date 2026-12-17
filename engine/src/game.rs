//! 一局牌的狀態機。`apply` 回傳新狀態，不改動原本的狀態。
pub use crate::claims::{can_discard_after, swap_forbidden, Action};
use crate::claims::{chi_starts, used_tiles, ActionList};
use crate::hand::{waits, with};
use crate::meld::{Meld, MeldKind};
use crate::rules::{Rules, TaiKind};
use crate::scoring::{payments, score, TaiSheet, WinContext, WinSource};
use crate::tiles::{
    is_flower, Counts, Tile, COPIES, FLOWERS, FLOWER_BASE, HAND_SIZE, KINDS, MELDS_TO_WIN,
    TILE_TOTAL,
};

/// 牌尾不摸的張數。
pub const RESERVED: usize = 16;
// 最多摸 64 張，加上每家最多五次吃碰後的出牌
const MAX_DISCARDS: usize = 96;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub dealer: u8,
    /// 0 東、1 南、2 西、3 北。
    pub round_wind: u8,
    /// 已連莊次數。
    pub streak: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Discard {
    pub seat: u8,
    pub tile: Tile,
    /// 已被吃碰槓或胡走。
    pub claimed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    SelfDraw,
    Discard,
    RobKan,
    SevenFlowers,
    Exhausted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandResult {
    pub outcome: Outcome,
    pub winner: Option<usize>,
    /// 獨付的人；自摸與流局為 None。
    pub payer: Option<usize>,
    pub tile: Option<Tile>,
    /// 不含莊家與連莊台。
    pub tai: TaiSheet,
    pub payments: [i32; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Turn {
        seat: u8,
        /// 吃碰之後出牌時為 None，此時不能胡也不能槓。
        drawn: Option<Tile>,
        source: WinSource,
        can_win: bool,
        /// 吃碰後當下不能打的牌。
        forbidden: u64,
    },
    /// 依序詢問其他三家。`intents` 在全部問完前不公開。
    Claim {
        from: u8,
        tile: Tile,
        rob: bool,
        offset: u8,
        intents: [Action; 4],
    },
    Over(HandResult),
}

#[derive(Clone, Copy, Debug)]
pub struct Game {
    rules: Rules,
    setup: Setup,
    wall: [Tile; TILE_TOTAL],
    head: usize,
    tail: usize,
    hands: [Counts; 4],
    melds: [[Meld; MELDS_TO_WIN]; 4],
    meld_counts: [usize; 4],
    flowers: [u8; 4],
    discards: [Discard; MAX_DISCARDS],
    discard_count: usize,
    /// 16 張狀態下聽的牌。
    waits: [u64; 4],
    locked: [bool; 4],
    /// 還沒摸過第一張，且沒有人吃碰槓。
    untouched: [bool; 4],
    phase: Phase,
}

const NO_MELD: Meld = Meld {
    kind: MeldKind::Chi,
    tile: 0,
};
const NO_DISCARD: Discard = Discard {
    seat: 0,
    tile: 0,
    claimed: false,
};

impl Game {
    pub fn new(rules: Rules, setup: Setup, seed: u64) -> Self {
        let mut wall: [Tile; TILE_TOTAL] = std::array::from_fn(|i| {
            if i < KINDS * COPIES as usize {
                (i / COPIES as usize) as Tile
            } else {
                (i - KINDS * 3) as Tile
            }
        });
        fastrand::Rng::with_seed(seed).shuffle(&mut wall);
        Self::from_wall(rules, setup, wall).expect("洗出的牌牆必須正確")
    }

    /// 從指定牌牆開局：前 64 張依莊家起的順序每家 16 張，之後從前端摸、從尾端補。
    pub fn from_wall(rules: Rules, setup: Setup, wall: [Tile; TILE_TOTAL]) -> Result<Self, String> {
        if setup.dealer > 3 || setup.round_wind > 3 {
            return Err(format!("莊家與圈風必須是 0 到 3：{setup:?}"));
        }
        let mut seen = [0u8; KINDS + FLOWERS];
        for &tile in &wall {
            *seen
                .get_mut(tile as usize)
                .ok_or_else(|| format!("不存在的牌：{tile}"))? += 1;
        }
        if seen
            .iter()
            .enumerate()
            .any(|(k, &n)| n != if k < KINDS { COPIES } else { 1 })
        {
            return Err("牌牆的張數不正確".into());
        }
        let game = Self {
            rules,
            setup,
            wall,
            head: 4 * HAND_SIZE,
            tail: TILE_TOTAL,
            hands: [[0; KINDS]; 4],
            melds: [[NO_MELD; MELDS_TO_WIN]; 4],
            meld_counts: [0; 4],
            flowers: [0; 4],
            discards: [NO_DISCARD; MAX_DISCARDS],
            discard_count: 0,
            waits: [0; 4],
            locked: [false; 4],
            untouched: [true; 4],
            phase: Phase::Over(no_winner()),
        };
        Ok(game.deal())
    }

    pub fn rules(&self) -> &Rules {
        &self.rules
    }
    pub fn setup(&self) -> Setup {
        self.setup
    }
    pub fn phase(&self) -> &Phase {
        &self.phase
    }
    pub fn hand(&self, seat: usize) -> &Counts {
        &self.hands[seat]
    }
    pub fn melds(&self, seat: usize) -> &[Meld] {
        &self.melds[seat][..self.meld_counts[seat]]
    }
    pub fn flowers(&self, seat: usize) -> u8 {
        self.flowers[seat]
    }
    pub fn discards(&self) -> &[Discard] {
        &self.discards[..self.discard_count]
    }
    pub fn is_locked(&self, seat: usize) -> bool {
        self.locked[seat]
    }
    /// 出牌後 16 張狀態下聽的牌（位元遮罩）。
    pub fn waits(&self, seat: usize) -> u64 {
        self.waits[seat]
    }
    pub fn draws_left(&self) -> usize {
        (self.tail - self.head).saturating_sub(RESERVED)
    }
    pub fn remaining_wall(&self) -> impl Iterator<Item = Tile> + '_ {
        self.wall[self.head..self.tail].iter().copied()
    }

    pub fn result(&self) -> Option<&HandResult> {
        match &self.phase {
            Phase::Over(result) => Some(result),
            _ => None,
        }
    }

    /// 現在該做決定的座位；牌局結束為 None。
    pub fn actor(&self) -> Option<usize> {
        match self.phase {
            Phase::Turn { seat, .. } => Some(seat as usize),
            Phase::Claim { from, offset, .. } => Some((from + offset) as usize % 4),
            Phase::Over(_) => None,
        }
    }

    pub fn legal_actions(&self) -> ActionList {
        match self.phase {
            Phase::Turn {
                seat,
                drawn,
                can_win,
                forbidden,
                ..
            } => self.turn_actions(seat as usize, drawn.is_some(), can_win, forbidden),
            Phase::Claim {
                from,
                tile,
                rob,
                offset,
                ..
            } => self.claim_actions(from, tile, rob, offset),
            Phase::Over(_) => ActionList::new(),
        }
    }

    pub fn apply(&self, action: Action) -> Result<Self, String> {
        if !self.legal_actions().contains(&action) {
            return Err(format!("不合法的動作：{action:?}"));
        }
        Ok(match self.phase {
            Phase::Turn { seat, source, .. } => self.take_turn(seat as usize, source, action),
            Phase::Claim {
                from,
                tile,
                rob,
                offset,
                intents,
            } => self.answer(from, tile, rob, offset, intents, action),
            Phase::Over(_) => unreachable!("牌局結束後沒有合法動作"),
        })
    }

    // ---- 合法動作 ----

    fn turn_actions(
        &self,
        seat: usize,
        has_drawn: bool,
        can_win: bool,
        forbidden: u64,
    ) -> ActionList {
        let mut list = ActionList::new();
        let hand = &self.hands[seat];
        if can_win {
            list.push(Action::Win);
        }
        for tile in (0..KINDS as Tile).filter(|&t| hand[t as usize] > 0 && forbidden >> t & 1 == 0)
        {
            list.push(Action::Discard(tile));
        }
        if has_drawn && self.draws_left() > 0 {
            for tile in (0..KINDS as Tile).filter(|&t| hand[t as usize] == COPIES) {
                list.push(Action::ConcealedKan(tile));
            }
            let pons = self.melds(seat).iter().filter(|m| m.kind == MeldKind::Pon);
            for meld in pons.filter(|m| hand[m.tile as usize] > 0) {
                list.push(Action::AddedKan(meld.tile));
            }
        }
        list
    }

    /// 沒有可選的動作時為空，不會只剩「過」。
    fn claim_actions(&self, from: u8, tile: Tile, rob: bool, offset: u8) -> ActionList {
        let seat = (from + offset) as usize % 4;
        let hand = &self.hands[seat];
        let mut list = ActionList::new();
        if self.waits[seat] >> tile & 1 == 1 && !self.locked[seat] {
            list.push(Action::Win);
        }
        if !rob {
            let held = hand[tile as usize];
            if held >= 3 && self.draws_left() > 0 {
                list.push(Action::OpenKan);
            }
            if held >= 2 && can_discard_after(hand, Action::Pon, tile) {
                list.push(Action::Pon);
            }
            if offset == 1 {
                let chis = chi_starts(hand, tile).map(Action::Chi);
                chis.filter(|&c| can_discard_after(hand, c, tile))
                    .for_each(|c| list.push(c));
            }
        }
        if !list.is_empty() {
            list.push(Action::Pass);
        }
        list
    }

    // ---- 狀態轉換：取得自己的複本，改完後回傳 ----

    fn deal(mut self) -> Self {
        for i in 0..4 * HAND_SIZE {
            let seat = (self.setup.dealer as usize + i / HAND_SIZE) % 4;
            self.receive(seat, self.wall[i]);
        }
        for offset in 0..4 {
            let seat = (self.setup.dealer as usize + offset) % 4;
            let mut missing = HAND_SIZE - self.hands[seat].iter().sum::<u8>() as usize;
            while missing > 0 {
                self.tail -= 1;
                missing -= self.receive(seat, self.wall[self.tail]) as usize;
            }
            self = self.refresh_waits(seat);
        }
        match self.seven_flowers() {
            Some(over) => over,
            None => self.draw(self.setup.dealer as usize, WinSource::SelfDraw),
        }
    }

    /// 花牌放到一旁，其餘進手牌；回傳是否進了手牌。
    fn receive(&mut self, seat: usize, tile: Tile) -> bool {
        if is_flower(tile) {
            self.flowers[seat] |= 1 << (tile - FLOWER_BASE);
            return false;
        }
        self.hands[seat][tile as usize] += 1;
        true
    }

    fn refresh_waits(mut self, seat: usize) -> Self {
        self.waits[seat] = waits(&self.hands[seat], self.meld_counts[seat]);
        self
    }

    /// 摸牌；槓後與補花從牌尾拿。沒牌可摸就流局。
    fn draw(mut self, seat: usize, source: WinSource) -> Self {
        let mut from_tail = source == WinSource::KanDraw;
        while self.draws_left() > 0 {
            let tile = if from_tail {
                self.tail -= 1;
                self.wall[self.tail]
            } else {
                self.head += 1;
                self.wall[self.head - 1]
            };
            if !self.receive(seat, tile) {
                if let Some(over) = self.seven_flowers() {
                    return over;
                }
                from_tail = true;
                continue;
            }
            self.locked[seat] = false;
            let can_win = self.waits[seat] >> tile & 1 == 1;
            self.phase = Phase::Turn {
                seat: seat as u8,
                drawn: Some(tile),
                source,
                can_win,
                forbidden: 0,
            };
            return self;
        }
        self.phase = Phase::Over(no_winner());
        self
    }

    /// 一家有七張花、另一家拿著最後一張時，前者立即胡牌。
    fn seven_flowers(mut self) -> Option<Self> {
        let holder = |count: u32| (0..4).find(|&s| self.flowers[s].count_ones() == count);
        let (winner, payer) = (holder(FLOWERS as u32 - 1)?, holder(1)?);
        let tai = TaiSheet::default().plus(&self.rules, TaiKind::SevenFlowers, 1);
        self.phase =
            Phase::Over(self.settle(Outcome::SevenFlowers, winner, Some(payer), None, tai));
        Some(self)
    }

    fn settle(
        &self,
        outcome: Outcome,
        winner: usize,
        payer: Option<usize>,
        tile: Option<Tile>,
        tai: TaiSheet,
    ) -> HandResult {
        let Setup { dealer, streak, .. } = self.setup;
        let payments = payments(
            &self.rules,
            winner,
            payer,
            dealer as usize,
            streak,
            tai.total(),
        );
        HandResult {
            outcome,
            winner: Some(winner),
            payer,
            tile,
            tai,
            payments,
        }
    }

    /// `hand` 已包含胡的那張。
    fn win(
        mut self,
        seat: usize,
        hand: Counts,
        tile: Tile,
        source: WinSource,
        payer: Option<usize>,
    ) -> Self {
        let context = WinContext {
            hand,
            melds: self.melds(seat),
            flowers: self.flowers[seat],
            win_tile: tile,
            source,
            last_tile: self.draws_left() == 0,
            first_turn: self.untouched[seat],
            seat_wind: (seat as u8 + 4 - self.setup.dealer) % 4,
            round_wind: self.setup.round_wind,
        };
        let tai = score(&context, &self.rules).expect("可以胡時一定算得出台數");
        let outcome = match source {
            WinSource::Discard => Outcome::Discard,
            WinSource::RobKan => Outcome::RobKan,
            WinSource::SelfDraw | WinSource::KanDraw => Outcome::SelfDraw,
        };
        self.phase = Phase::Over(self.settle(outcome, seat, payer, Some(tile), tai));
        self
    }

    fn take_turn(mut self, seat: usize, source: WinSource, action: Action) -> Self {
        let Phase::Turn { drawn, .. } = self.phase else {
            unreachable!("只在自己回合呼叫")
        };
        match action {
            Action::Win => {
                let tile = drawn.expect("有摸牌才能自摸");
                self.win(seat, self.hands[seat], tile, source, None)
            }
            Action::Discard(tile) => {
                self.hands[seat] = with(&self.hands[seat], tile, -1);
                self.discards[self.discard_count] = Discard {
                    seat: seat as u8,
                    tile,
                    claimed: false,
                };
                self.discard_count += 1;
                self.untouched[seat] = false;
                self.refresh_waits(seat)
                    .ask(seat as u8, tile, false, 1, [Action::Pass; 4])
            }
            Action::ConcealedKan(tile) => {
                self.hands[seat] = with(&self.hands[seat], tile, -(COPIES as i8));
                self.add_meld(
                    seat,
                    Meld {
                        kind: MeldKind::ConcealedKan,
                        tile,
                    },
                )
                .refresh_waits(seat)
                .draw(seat, WinSource::KanDraw)
            }
            Action::AddedKan(tile) => {
                self.hands[seat] = with(&self.hands[seat], tile, -1);
                self.refresh_waits(seat)
                    .ask(seat as u8, tile, true, 1, [Action::Pass; 4])
            }
            _ => unreachable!("已檢查過合法性"),
        }
    }

    fn add_meld(mut self, seat: usize, meld: Meld) -> Self {
        self.melds[seat][self.meld_counts[seat]] = meld;
        self.meld_counts[seat] += 1;
        self.untouched = [false; 4];
        self
    }

    /// 從 `offset` 起找下一個有動作可選的人；都沒有就結算各家意願。
    fn ask(mut self, from: u8, tile: Tile, rob: bool, offset: u8, intents: [Action; 4]) -> Self {
        match (offset..4).find(|&o| !self.claim_actions(from, tile, rob, o).is_empty()) {
            Some(offset) => {
                self.phase = Phase::Claim {
                    from,
                    tile,
                    rob,
                    offset,
                    intents,
                };
                self
            }
            None => self.resolve(from, tile, rob, intents),
        }
    }

    fn answer(
        mut self,
        from: u8,
        tile: Tile,
        rob: bool,
        offset: u8,
        mut intents: [Action; 4],
        action: Action,
    ) -> Self {
        let seat = (from + offset) as usize % 4;
        if action == Action::Win {
            // 由近到遠詢問，第一個要胡的就是截胡者
            if !rob {
                self.discards[self.discard_count - 1].claimed = true;
            }
            let source = if rob {
                WinSource::RobKan
            } else {
                WinSource::Discard
            };
            let hand = with(&self.hands[seat], tile, 1);
            return self.win(seat, hand, tile, source, Some(from as usize));
        }
        if self
            .claim_actions(from, tile, rob, offset)
            .contains(&Action::Win)
        {
            self.locked[seat] = true;
        }
        intents[offset as usize] = action;
        self.ask(from, tile, rob, offset + 1, intents)
    }

    /// 碰槓優先於吃；都沒有就換下家摸牌。
    fn resolve(mut self, from: u8, tile: Tile, rob: bool, intents: [Action; 4]) -> Self {
        if rob {
            let seat = from as usize;
            let count = self.meld_counts[seat];
            let pon = Meld {
                kind: MeldKind::Pon,
                tile,
            };
            let slot = self.melds[seat][..count]
                .iter_mut()
                .find(|m| **m == pon)
                .expect("加槓前必須碰過");
            slot.kind = MeldKind::AddedKan;
            return self.refresh_waits(seat).draw(seat, WinSource::KanDraw);
        }
        let find = |wanted: fn(&Action) -> bool| (1..4).find(|&o| wanted(&intents[o]));
        let taker = find(|a| matches!(a, Action::Pon | Action::OpenKan))
            .or_else(|| find(|a| matches!(a, Action::Chi(_))));
        let Some(offset) = taker else {
            return self.draw((from as usize + 1) % 4, WinSource::SelfDraw);
        };
        self.claim((from as usize + offset) % 4, tile, intents[offset])
    }

    fn claim(mut self, seat: usize, tile: Tile, action: Action) -> Self {
        self.discards[self.discard_count - 1].claimed = true;
        self.hands[seat] = used_tiles(action, tile).fold(self.hands[seat], |h, t| with(&h, t, -1));
        let meld = match action {
            Action::Chi(start) => Meld {
                kind: MeldKind::Chi,
                tile: start,
            },
            Action::Pon => Meld {
                kind: MeldKind::Pon,
                tile,
            },
            _ => Meld {
                kind: MeldKind::OpenKan,
                tile,
            },
        };
        let mut next = self.add_meld(seat, meld);
        if action == Action::OpenKan {
            return next.refresh_waits(seat).draw(seat, WinSource::KanDraw);
        }
        next.phase = Phase::Turn {
            seat: seat as u8,
            drawn: None,
            source: WinSource::SelfDraw,
            can_win: false,
            forbidden: swap_forbidden(action, tile),
        };
        next
    }
}

fn no_winner() -> HandResult {
    HandResult {
        outcome: Outcome::Exhausted,
        winner: None,
        payer: None,
        tile: None,
        tai: TaiSheet::default(),
        payments: [0; 4],
    }
}
