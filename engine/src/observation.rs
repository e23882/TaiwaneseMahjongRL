//! 單一玩家合法看得到的資訊。座位以自己為準：0 自己、1 下家、2 對家、3 上家。
//!
//! 不含累計點數，也不含別家是摸打或手切。
use crate::claims::ActionList;
use crate::game::{Discard, Game, Phase};
use crate::meld::{Meld, HIDDEN};
use crate::tiles::{Counts, Tile};

#[derive(Clone, Debug)]
pub struct Observation {
    pub hand: Counts,
    /// 自己剛摸進的牌。
    pub drawn: Option<Tile>,
    pub melds: [Vec<Meld>; 4],
    /// 花牌遮罩。
    pub flowers: [u8; 4],
    /// 依打出順序。
    pub discards: Vec<Discard>,
    /// 等待自己回應的牌（別家打出或加槓）。
    pub offered: Option<Discard>,
    pub draws_left: usize,
    pub round_wind: u8,
    pub dealer: u8,
    pub streak: u32,
    /// 過水中：下次摸牌前不能胡別人的牌。
    pub locked: bool,
    /// 沒輪到自己時為空。
    pub legal: ActionList,
}

impl Observation {
    /// 門風由莊家位置推算。
    pub fn seat_wind(&self) -> u8 {
        (4 - self.dealer) % 4
    }
}

impl Game {
    pub fn observe(&self, seat: usize) -> Observation {
        let absolute = |relative: usize| (seat + relative) % 4;
        let relative = |other: u8| (other + 4 - seat as u8) % 4;
        let acting = self.actor() == Some(seat);
        let setup = self.setup();
        Observation {
            hand: *self.hand(seat),
            drawn: match self.phase() {
                Phase::Turn { drawn, .. } if acting => *drawn,
                _ => None,
            },
            melds: std::array::from_fn(|r| {
                let hide = |m: &Meld| {
                    if r != 0 && m.is_concealed() {
                        Meld { tile: HIDDEN, ..*m }
                    } else {
                        *m
                    }
                };
                self.melds(absolute(r)).iter().map(hide).collect()
            }),
            flowers: std::array::from_fn(|r| self.flowers(absolute(r))),
            discards: self
                .discards()
                .iter()
                .map(|d| Discard {
                    seat: relative(d.seat),
                    ..*d
                })
                .collect(),
            offered: match self.phase() {
                Phase::Claim { from, tile, .. } if acting => Some(Discard {
                    seat: relative(*from),
                    tile: *tile,
                    claimed: false,
                }),
                _ => None,
            },
            draws_left: self.draws_left(),
            round_wind: setup.round_wind,
            dealer: relative(setup.dealer),
            streak: setup.streak,
            locked: self.is_locked(seat),
            legal: if acting {
                self.legal_actions()
            } else {
                ActionList::new()
            },
        }
    }
}
