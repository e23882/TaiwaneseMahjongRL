//! 計分設定，來源是 `rules.toml`。
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::OnceLock;

macro_rules! tai_kinds {
    ($($variant:ident $key:literal $label:literal),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
        pub enum TaiKind { $($variant),* }

        impl TaiKind {
            pub const ALL: [TaiKind; TaiKind::COUNT] = [$(TaiKind::$variant),*];
            pub const COUNT: usize = [$($key),*].len();

            /// `rules.toml` 中的鍵。
            pub fn key(self) -> &'static str { match self { $(TaiKind::$variant => $key),* } }
            pub fn label(self) -> &'static str { match self { $(TaiKind::$variant => $label),* } }
        }
    };
}

tai_kinds! {
    Concealed "concealed" "門清",
    SelfDraw "self_draw" "自摸",
    ConcealedSelfDraw "concealed_self_draw" "門清自摸",
    RoundWind "round_wind" "圈風",
    SeatWind "seat_wind" "門風",
    Dragon "dragon" "三元牌",
    Flower "flower" "正花",
    SingleWait "single_wait" "獨聽",
    RobKan "rob_kan" "搶槓",
    KanDraw "kan_draw" "槓上開花",
    LastDraw "last_draw" "海底撈月",
    AllMelded "all_melded" "全求",
    ThreeConcealed "three_concealed" "三暗刻",
    FourConcealed "four_concealed" "四暗刻",
    FiveConcealed "five_concealed" "五暗刻",
    AllTriplets "all_triplets" "碰碰胡",
    HalfFlush "half_flush" "混一色",
    FullFlush "full_flush" "清一色",
    SmallDragons "small_dragons" "小三元",
    BigDragons "big_dragons" "大三元",
    SmallWinds "small_winds" "小四喜",
    BigWinds "big_winds" "大四喜",
    SevenFlowers "seven_flowers" "七搶一",
    Heaven "heaven" "天胡",
    Earth "earth" "地胡",
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rules {
    pub base: i32,
    pub per_tai: i32,
    pub dealer: i32,
    pub streak: i32,
    /// 連莊超過這個次數就中止整將。
    pub max_streak: u32,
    tai: [u8; TaiKind::COUNT],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RulesFile {
    base: u16,
    per_tai: u16,
    dealer: u8,
    streak: u8,
    max_streak: u16,
    tai: BTreeMap<String, u8>,
}

impl Rules {
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: RulesFile = toml::from_str(text).map_err(|e| format!("規則檔格式錯誤：{e}"))?;
        if file.base == 0 || file.per_tai == 0 {
            return Err("底和每台點數必須大於 0".into());
        }
        if let Some(key) = file
            .tai
            .keys()
            .find(|k| TaiKind::ALL.iter().all(|t| t.key() != *k))
        {
            return Err(format!("不認得的台數項目：{key}"));
        }
        let mut tai = [0; TaiKind::COUNT];
        for kind in TaiKind::ALL {
            tai[kind as usize] = *file
                .tai
                .get(kind.key())
                .ok_or_else(|| format!("缺少台數項目：{}（{}）", kind.key(), kind.label()))?;
        }
        Ok(Self {
            base: file.base.into(),
            per_tai: file.per_tai.into(),
            dealer: file.dealer.into(),
            streak: file.streak.into(),
            max_streak: file.max_streak.into(),
            tai,
        })
    }

    pub fn tai(&self, kind: TaiKind) -> u8 {
        self.tai[kind as usize]
    }

    /// 莊家輸贏時另加的台數：莊家台加上連 N 拉 N。
    pub fn dealer_tai(&self, streak: u32) -> i32 {
        self.dealer + self.streak * streak as i32
    }
}

impl Default for Rules {
    fn default() -> Self {
        static DEFAULT: OnceLock<Rules> = OnceLock::new();
        *DEFAULT.get_or_init(|| {
            Rules::parse(include_str!("../rules.toml")).expect("內建規則檔必須正確")
        })
    }
}
