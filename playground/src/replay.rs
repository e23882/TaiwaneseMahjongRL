//! 給網頁的重播資料。座位一律為絕對座位 0–3（甲乙丙丁）。
use crate::narrate;
use crate::simulate::{HandId, Played};
use mahjong_engine::game::{Game, HandResult, Outcome, Phase};
use mahjong_engine::hand::waits;
use mahjong_engine::match_state::Match;
use mahjong_engine::meld::MeldKind;
use mahjong_engine::tiles::{Tile, FLOWER_BASE, KINDS};
use serde::Serialize;

#[derive(Serialize)]
pub struct Replay {
    pub id: HandId,
    #[serde(flatten)]
    pub hand: HandInfo,
    pub frames: Vec<Frame>,
    pub result: ResultView,
}

#[derive(Clone, Copy, Serialize)]
pub struct HandInfo {
    pub dealer: u8,
    pub round_wind: u8,
    pub streak: u32,
    pub scores_before: [i32; 4],
}

#[derive(Serialize)]
pub struct Frame {
    pub log: Vec<String>,
    /// 造成這一格的是第幾步（從 0 起算）；開局那格為 None。
    pub step: Option<usize>,
    /// 該做決定的人。
    pub actor: Option<usize>,
    pub draws_left: usize,
    pub seats: [SeatView; 4],
    pub discards: Vec<DiscardView>,
    /// 正在等別家回應的牌。
    pub offered: Option<Tile>,
}

#[derive(Serialize)]
pub struct SeatView {
    /// 看不到牌面的手牌張數。
    pub hidden: usize,
    /// 已排序，不含剛摸的那張。
    pub hand: Vec<Tile>,
    pub drawn: Option<Tile>,
    pub melds: Vec<MeldView>,
    pub flowers: Vec<Tile>,
    pub waits: Vec<Tile>,
    /// 剛吃碰完，當下不能打的牌。
    pub forbidden: Vec<Tile>,
    pub locked: bool,
}

#[derive(Serialize)]
pub struct MeldView {
    pub kind: &'static str,
    /// 別家的暗槓看不到牌面，此時為空。
    pub tiles: Vec<Tile>,
    pub concealed: bool,
}

#[derive(Serialize)]
pub struct DiscardView {
    pub seat: u8,
    pub tile: Tile,
    pub claimed: bool,
}

#[derive(Serialize)]
pub struct ResultView {
    pub outcome: &'static str,
    pub winner: Option<usize>,
    pub payer: Option<usize>,
    pub tile: Option<Tile>,
    pub items: Vec<TaiItem>,
    pub hand_tai: i32,
    /// 莊家輸贏時另加的台數。
    pub dealer_tai: i32,
    pub base: i32,
    pub per_tai: i32,
    pub payments: [i32; 4],
    pub scores_after: [i32; 4],
    /// 這局之後整將因連莊過多而中止。
    pub match_aborted: bool,
}

#[derive(Serialize)]
pub struct TaiItem {
    pub label: &'static str,
    pub tai: u8,
}

/// 一將中某一局的摘要。
#[derive(Serialize)]
pub struct Summary {
    #[serde(flatten)]
    pub hand: HandInfo,
    pub result: ResultView,
}

impl Replay {
    pub fn new(id: HandId, played: &Played) -> Self {
        Self {
            id,
            hand: HandInfo::new(&played.before),
            frames: frames(played, None),
            result: ResultView::new(played),
        }
    }
}

impl Summary {
    pub fn new(played: &Played) -> Self {
        Self {
            hand: HandInfo::new(&played.before),
            result: ResultView::new(played),
        }
    }
}

impl HandInfo {
    pub fn new(table: &Match) -> Self {
        Self {
            dealer: table.dealer,
            round_wind: table.round_wind,
            streak: table.streak,
            scores_before: table.scores,
        }
    }
}

impl ResultView {
    pub fn new(played: &Played) -> Self {
        let result: &HandResult = played.last().result().expect("對局必定打完");
        let rules = played.before.rules;
        Self {
            outcome: outcome_label(result.outcome as u8),
            winner: result.winner,
            payer: result.payer,
            tile: result.tile,
            items: result
                .tai
                .entries()
                .map(|(kind, tai)| TaiItem {
                    label: kind.label(),
                    tai,
                })
                .collect(),
            hand_tai: result.tai.total(),
            dealer_tai: rules.dealer_tai(played.before.streak),
            base: rules.base,
            per_tai: rules.per_tai,
            payments: result.payments,
            scores_after: played.after().scores,
            match_aborted: played.after().aborted(),
        }
    }
}

/// 結果種類的名稱，順序與 `Outcome` 相同。
pub fn outcome_label(outcome: u8) -> &'static str {
    const LABELS: [&str; 5] = ["自摸", "放銃", "搶槓", "七搶一", "流局"];
    LABELS.get(outcome as usize).copied().unwrap_or("未知")
}

/// `viewer` 有值時，牌局結束前只含該座位看得到的內容。
pub fn frames(played: &Played, viewer: Option<usize>) -> Vec<Frame> {
    let opening = narrate::opening(&played.start, viewer);
    let mut frames = vec![frame(&played.start, opening, None, viewer)];
    let mut before = &played.start;
    for (step, (action, after)) in played.steps.iter().enumerate() {
        let log = narrate::step(before, *action, after, viewer);
        // 沒有人吃碰的詢問過程不單獨成一格
        if !log.is_empty() {
            frames.push(frame(after, log, Some(step), viewer));
        }
        before = after;
    }
    frames
}

fn frame(game: &Game, log: Vec<String>, step: Option<usize>, viewer: Option<usize>) -> Frame {
    // 結束後攤牌
    let viewer = viewer.filter(|_| game.result().is_none());
    let claiming = matches!(game.phase(), Phase::Claim { .. });
    let is_other = |seat: usize| viewer.is_some_and(|v| v != seat);
    Frame {
        log,
        step,
        // 別家正在考慮吃碰胡，等於透露手牌
        actor: game.actor().filter(|&seat| !(claiming && is_other(seat))),
        draws_left: game.draws_left(),
        seats: std::array::from_fn(|seat| {
            let view = seat_view(game, seat);
            if is_other(seat) {
                cover(view)
            } else {
                view
            }
        }),
        discards: game
            .discards()
            .iter()
            .map(|d| DiscardView {
                seat: d.seat,
                tile: d.tile,
                claimed: d.claimed,
            })
            .collect(),
        offered: match *game.phase() {
            Phase::Claim { tile, .. } => Some(tile),
            _ => None,
        },
    }
}

fn seat_view(game: &Game, seat: usize) -> SeatView {
    let (mut drawn, mut blocked) = (None, 0);
    if let Phase::Turn {
        seat: turn,
        drawn: tile,
        forbidden,
        ..
    } = *game.phase()
    {
        if turn as usize == seat {
            (drawn, blocked) = (tile, forbidden);
        }
    }
    // 自摸結束時，把胡的那張分開顯示
    if let Some(result) = game.result() {
        if result.outcome == Outcome::SelfDraw && result.winner == Some(seat) {
            drawn = result.tile;
        }
    }
    let mut counts = *game.hand(seat);
    if let Some(tile) = drawn {
        counts[tile as usize] -= 1;
    }
    let melds = game.melds(seat);
    let ready = counts.iter().sum::<u8>() as usize + 3 * melds.len() == 16;
    SeatView {
        hidden: 0,
        hand: expand(&counts),
        drawn,
        melds: melds
            .iter()
            .map(|m| MeldView {
                kind: match m.kind {
                    MeldKind::Chi => "吃",
                    MeldKind::Pon => "碰",
                    MeldKind::OpenKan => "明槓",
                    MeldKind::AddedKan => "加槓",
                    MeldKind::ConcealedKan => "暗槓",
                },
                tiles: m.tiles().collect(),
                concealed: m.is_concealed(),
            })
            .collect(),
        flowers: (0..8)
            .filter(|i| game.flowers(seat) >> i & 1 == 1)
            .map(|i| FLOWER_BASE + i)
            .collect(),
        waits: if ready {
            in_mask(waits(&counts, melds.len()))
        } else {
            Vec::new()
        },
        forbidden: in_mask(blocked),
        locked: game.is_locked(seat),
    }
}

/// 只留下牌桌上公開的部分。
fn cover(view: SeatView) -> SeatView {
    let hide = |meld: MeldView| MeldView {
        tiles: if meld.concealed {
            Vec::new()
        } else {
            meld.tiles
        },
        ..meld
    };
    SeatView {
        hidden: view.hand.len() + view.drawn.is_some() as usize,
        hand: Vec::new(),
        drawn: None,
        melds: view.melds.into_iter().map(hide).collect(),
        flowers: view.flowers,
        waits: Vec::new(),
        forbidden: Vec::new(),
        locked: false,
    }
}

fn expand(counts: &[u8; KINDS]) -> Vec<Tile> {
    let tiles = (0..KINDS).flat_map(|t| std::iter::repeat_n(t as Tile, counts[t] as usize));
    tiles.collect()
}

fn in_mask(mask: u64) -> Vec<Tile> {
    (0..KINDS as Tile).filter(|t| mask >> t & 1 == 1).collect()
}
