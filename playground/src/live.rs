//! 觀看訓練中的牌桌。訓練程式輸出每桌的發牌種子與動作，這裡重現成桌面。
use crate::replay::{frames, outcome_label, Frame, HandInfo, ResultView};
use crate::simulate::Played;
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::Rules;
use mahjong_engine::tiles::{Tile, KINDS};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

/// 對局中每秒都會輸出，超過這麼久沒更新就視為停止。
const STALE_PLAY_SECONDS: f64 = 15.0;
/// 更新網路期間不會輸出，可以等比較久。
const STALE_LEARN_SECONDS: f64 = 900.0;

/// 訓練程式輸出的檔案，欄位順序與 `bindings` 的 `Snapshot` 一致。
#[derive(Deserialize)]
struct Saved {
    iteration: u64,
    stage: String,
    time: f64,
    phase: String,
    old_seats: Vec<[bool; 4]>,
    /// 舊版的訓練程式沒有這個欄位。
    #[serde(default)]
    exploiter_seats: Vec<[bool; 4]>,
    tables: Vec<SavedTable>,
}

#[derive(Deserialize)]
struct SavedTable(
    bool,
    u8,
    u8,
    u32,
    [i32; 4],
    u32,
    u64,
    Vec<usize>,
    Option<(u8, i8, i32)>,
);

#[derive(Serialize)]
pub struct Overview {
    #[serde(flatten)]
    status: Status,
    /// 內容和 `since` 相同時不重送。
    tables: Option<Vec<Thumbnail>>,
}

#[derive(Clone, Serialize)]
struct Status {
    iteration: u64,
    stage: String,
    time: f64,
    /// `play` 對局中、`learn` 更新網路中、`stopped` 沒有在訓練。
    phase: &'static str,
    age_seconds: f64,
}

/// 縮圖需要的最少資料。
#[derive(Serialize)]
struct Thumbnail {
    done: bool,
    dealer: u8,
    round_wind: u8,
    streak: u32,
    hand_number: u32,
    draws_left: usize,
    hands: [Vec<Tile>; 4],
    melds: [Vec<Vec<Tile>>; 4],
    /// （座位、牌、是否被吃碰槓胡走）。
    discards: Vec<(u8, Tile, bool)>,
    /// 最近結束的一局。
    last: Option<LastHand>,
}

#[derive(Serialize)]
struct LastHand {
    outcome: &'static str,
    winner: Option<usize>,
    tai: i32,
}

#[derive(Serialize)]
pub struct TableView {
    #[serde(flatten)]
    status: Status,
    index: usize,
    done: bool,
    hand_number: u32,
    old_seats: [bool; 4],
    exploiter_seats: [bool; 4],
    #[serde(flatten)]
    hand: HandInfo,
    frames: Vec<Frame>,
    result: Option<ResultView>,
}

pub fn overview(run: &Path, since: f64) -> Result<Overview, String> {
    announce(run)?;
    let saved = read(run)?;
    let status = status(&saved)?;
    let thumbnails = || saved.tables.iter().map(thumbnail).collect::<Result<_, _>>();
    Ok(Overview {
        tables: (saved.time != since).then(thumbnails).transpose()?,
        status,
    })
}

pub fn table(run: &Path, index: usize) -> Result<TableView, String> {
    announce(run)?;
    let saved = read(run)?;
    let table = saved.tables.get(index).ok_or("沒有這一桌")?;
    let played = replay(table)?;
    Ok(TableView {
        status: status(&saved)?,
        index,
        done: table.0,
        hand_number: table.5 + 1,
        old_seats: saved.old_seats.get(index).copied().unwrap_or_default(),
        exploiter_seats: saved
            .exploiter_seats
            .get(index)
            .copied()
            .unwrap_or_default(),
        hand: HandInfo::new(&played.before),
        frames: frames(&played, None),
        result: (played.last().result().is_some()).then(|| ResultView::new(&played)),
    })
}

/// 讓訓練程式知道有人在看。一定要寫入內容：Windows 重寫空檔不會更新修改時間。
fn announce(run: &Path) -> Result<(), String> {
    std::fs::write(run.join("WATCHING"), "watching").map_err(|e| format!("無法通知訓練程式：{e}"))
}

fn read(run: &Path) -> Result<Saved, String> {
    let path = run.join("live.json");
    if !path.exists() {
        return Err("還沒有牌桌資料。訓練程式重新啟動後，這裡就會出現正在打的牌桌。".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("讀不到牌桌資料：{e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("牌桌資料格式不正確：{e}"))
}

fn status(saved: &Saved) -> Result<Status, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("系統時間不正確：{e}"))?;
    let age_seconds = now.as_secs_f64() - saved.time;
    let playing = saved.phase == "play";
    let patience = if playing {
        STALE_PLAY_SECONDS
    } else {
        STALE_LEARN_SECONDS
    };
    Ok(Status {
        iteration: saved.iteration,
        stage: saved.stage.clone(),
        time: saved.time,
        phase: match (age_seconds > patience, playing) {
            (true, _) => "stopped",
            (false, true) => "play",
            (false, false) => "learn",
        },
        age_seconds,
    })
}

fn replay(table: &SavedTable) -> Result<Played, String> {
    let &SavedTable(_, round_wind, dealer, streak, scores, hands_played, seed, ref actions, _) =
        table;
    if dealer > 3 || round_wind > 3 {
        return Err("牌桌資料的莊家或圈風不正確".into());
    }
    let before = Match {
        round_wind,
        dealer,
        streak,
        scores,
        hands_played,
        ..Match::new(Rules::default(), dealer)
    };
    Played::resume(before, seed, actions)
}

fn thumbnail(table: &SavedTable) -> Result<Thumbnail, String> {
    let played = replay(table)?;
    let game = played.last();
    let last = match game.result() {
        Some(result) => Some(LastHand {
            outcome: outcome_label(result.outcome as u8),
            winner: result.winner,
            tai: result.tai.total(),
        }),
        None => table.8.map(|(outcome, winner, tai)| LastHand {
            outcome: outcome_label(outcome),
            winner: usize::try_from(winner).ok(),
            tai,
        }),
    };
    let expand = |seat: usize| {
        let counts = game.hand(seat);
        let kinds = 0..KINDS;
        kinds
            .flat_map(|t| std::iter::repeat_n(t as Tile, counts[t] as usize))
            .collect()
    };
    Ok(Thumbnail {
        done: table.0,
        dealer: table.2,
        round_wind: table.1,
        streak: table.3,
        hand_number: table.5 + 1,
        draws_left: game.draws_left(),
        hands: std::array::from_fn(expand),
        melds: std::array::from_fn(|seat| {
            let melds = game.melds(seat).iter();
            melds.map(|m| m.tiles().collect()).collect()
        }),
        discards: game
            .discards()
            .iter()
            .map(|d| (d.seat, d.tile, d.claimed))
            .collect(),
        last,
    })
}
