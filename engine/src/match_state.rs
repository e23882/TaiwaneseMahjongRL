//! 一將：四圈，每圈四家各做一次莊；莊家胡牌或流局就連莊。連莊次數超過上限時中止。
use crate::game::{Game, Setup};
use crate::rules::Rules;

const ROUNDS: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
    pub rules: Rules,
    pub first_dealer: u8,
    pub round_wind: u8,
    pub dealer: u8,
    pub streak: u32,
    pub scores: [i32; 4],
    pub hands_played: u32,
}

impl Match {
    pub fn new(rules: Rules, first_dealer: u8) -> Self {
        assert!(first_dealer < 4, "座位必須是 0 到 3");
        Self {
            rules,
            first_dealer,
            round_wind: 0,
            dealer: first_dealer,
            streak: 0,
            scores: [0; 4],
            hands_played: 0,
        }
    }

    /// 打完四圈，或已中止。
    pub fn finished(&self) -> bool {
        self.round_wind == ROUNDS || self.aborted()
    }

    /// 連莊過多而中止。這一將的資料不可用於訓練。
    pub fn aborted(&self) -> bool {
        self.streak > self.rules.max_streak
    }

    pub fn setup(&self) -> Setup {
        Setup {
            dealer: self.dealer,
            round_wind: self.round_wind,
            streak: self.streak,
        }
    }

    pub fn deal(&self, seed: u64) -> Game {
        assert!(!self.finished(), "這一將已經結束");
        Game::new(self.rules, self.setup(), seed)
    }

    /// 記錄一局結果，回傳下一局的狀態。流局時 `winner` 為 None。
    pub fn advance(&self, payments: [i32; 4], winner: Option<u8>) -> Self {
        assert!(!self.finished(), "這一將已經結束");
        let scores = std::array::from_fn(|seat| self.scores[seat] + payments[seat]);
        let next = Self {
            scores,
            hands_played: self.hands_played + 1,
            ..*self
        };
        if winner.is_none_or(|w| w == self.dealer) {
            return Self {
                streak: self.streak + 1,
                ..next
            };
        }
        let dealer = (self.dealer + 1) % 4;
        let round_wind = self.round_wind + (dealer == self.first_dealer) as u8;
        Self {
            dealer,
            round_wind,
            streak: 0,
            ..next
        }
    }
}
