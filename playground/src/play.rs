//! 真人下場：真人固定坐甲，其他三家是電腦。
//!
//! 對局只記種子與動作，伺服器重開後能重現並繼續。傳給網頁的內容不含別家手牌。
use crate::opponents::{Opponents, SIMPLE};
use crate::replay::{frames, Frame, HandInfo, ResultView};
use crate::simulate::{mix, Played};
use mahjong_engine::claims::Action;
use mahjong_engine::features::{action_from_index, action_index};
use mahjong_engine::game::{Game, Phase};
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::Rules;
use mahjong_engine::tiles::Tile;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const HUMAN: usize = 0;

/// 存檔內容。
#[derive(Clone, Serialize, Deserialize)]
pub struct Record {
    pub id: String,
    pub seed: u32,
    /// 下家、對家、上家。
    pub opponents: [String; 3],
    /// 每局依序做過的動作編號。
    pub hands: Vec<Vec<usize>>,
}

#[derive(Clone)]
struct Session {
    record: Record,
    played: Played,
}

#[derive(Serialize)]
pub struct View {
    pub id: String,
    pub opponents: [String; 3],
    /// 第幾局，從 0 起算。
    pub hand_index: usize,
    /// 這局已做過的動作數；送出動作時要帶上，避免重複送出。
    pub turn: usize,
    #[serde(flatten)]
    pub hand: HandInfo,
    pub frames: Vec<Frame>,
    /// 輪到真人時可選的動作。
    pub choices: Vec<Choice>,
    pub result: Option<ResultView>,
    pub match_over: bool,
}

#[derive(Serialize)]
pub struct Choice {
    pub index: usize,
    pub kind: &'static str,
    /// 打出的牌、槓的牌，或吃成的順子。
    pub tiles: Vec<Tile>,
}

#[derive(Deserialize)]
pub struct NewGame {
    opponents: [String; 3],
}

#[derive(Deserialize)]
pub struct Move {
    id: String,
    hand_index: usize,
    turn: usize,
    action: usize,
}

/// 問 AI 某一步怎麼想。`turn` 是步數，等於目前步數時問的是眼前這一步。
#[derive(Deserialize)]
pub struct Ask {
    id: String,
    hand_index: usize,
    turn: usize,
    /// 解說用的版本；該家本身是 AI 時一律用它自己的版本。
    version: Option<String>,
}

#[derive(Serialize)]
pub struct Explanation {
    pub seat: usize,
    pub version: String,
    /// 是否就是坐在這一家的那個 AI。
    pub own: bool,
    pub options: Vec<Weighed>,
    /// 這一步實際做的動作；眼前這一步還沒做時為 None。
    pub chosen: Option<usize>,
}

#[derive(Serialize)]
pub struct Weighed {
    #[serde(flatten)]
    pub choice: Choice,
    pub probability: f64,
}

#[derive(Deserialize)]
pub struct NextHand {
    id: String,
    hand_index: usize,
}

pub struct Room {
    folder: PathBuf,
    opponents: Opponents,
    sessions: HashMap<String, Session>,
}

impl Room {
    /// `run` 是訓練資料夾，`folder` 用來存放對局。
    pub fn new(run: PathBuf, folder: PathBuf) -> Self {
        Self {
            folder,
            opponents: Opponents::new(run),
            sessions: HashMap::new(),
        }
    }

    pub fn create(&mut self, request: NewGame) -> Result<View, String> {
        for who in &request.opponents {
            if !self.opponents.exists(who)? {
                return Err(format!("沒有這個對手：{who}"));
            }
        }
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| format!("系統時間不正確：{e}"))?;
        let record = Record {
            id: now.as_millis().to_string(),
            seed: fastrand::u32(..),
            opponents: request.opponents,
            hands: vec![Vec::new()],
        };
        let session = Session::restore(record)?.run(&mut self.opponents)?;
        self.store(session)
    }

    pub fn view(&mut self, id: &str) -> Result<View, String> {
        Ok(self.session(id)?.view())
    }

    pub fn act(&mut self, request: Move) -> Result<View, String> {
        let session = self.session(&request.id)?;
        let now = (session.hand_index(), session.played.steps.len());
        if now != (request.hand_index, request.turn) {
            return Err("牌局已經往前進行，請重新整理".into());
        }
        let game = session.played.last();
        if game.actor() != Some(HUMAN) {
            return Err("還沒輪到你".into());
        }
        let action = action_from_index(game, request.action).ok_or("現在不能這樣做")?;
        let next = session.apply(action)?.run(&mut self.opponents)?;
        self.store(next)
    }

    pub fn next_hand(&mut self, request: NextHand) -> Result<View, String> {
        let session = self.session(&request.id)?;
        let over = session.played.last().result().is_some();
        if session.hand_index() != request.hand_index || !over {
            return Err("這局還沒打完，或已經換到下一局，請重新整理".into());
        }
        let next = session.next()?.run(&mut self.opponents)?;
        self.store(next)
    }

    /// 對局中只能問自己的決定，免得透露別家手牌；這局打完後每一步都能問。
    pub fn explain(&mut self, request: Ask) -> Result<Explanation, String> {
        let session = self.session(&request.id)?;
        let played = &session.played;
        if session.hand_index() != request.hand_index {
            return Err("只能看目前這一局，請重新整理".into());
        }
        let game = match request.turn {
            0 => &played.start,
            turn => &played.steps.get(turn - 1).ok_or("沒有這一步")?.1,
        };
        let seat = game.actor().ok_or("這一步沒有人要做決定")?;
        if seat != HUMAN && played.last().result().is_none() {
            return Err("這局打完才能看電腦的想法".into());
        }
        let seated = (seat != HUMAN).then(|| &session.record.opponents[seat - 1]);
        let own = seated.filter(|&who| who != SIMPLE).cloned();
        let version = match (&own, request.version) {
            (Some(who), _) => who.clone(),
            (None, Some(asked)) if asked != SIMPLE && self.opponents.exists(&asked)? => asked,
            (None, Some(asked)) => return Err(format!("沒有這個版本：{asked}")),
            (None, None) => self.opponents.newest()?,
        };
        let weighed = self.opponents.weigh(&version, game)?;
        let chosen = played.steps.get(request.turn);
        Ok(Explanation {
            seat,
            own: own.is_some(),
            options: weighed
                .into_iter()
                .map(|(action, probability)| Weighed {
                    choice: describe(game, action),
                    probability,
                })
                .collect(),
            chosen: chosen.map(|&(action, _)| action_index(game, action)),
            version,
        })
    }

    fn session(&mut self, id: &str) -> Result<Session, String> {
        if let Some(found) = self.sessions.get(id) {
            return Ok(found.clone());
        }
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_digit()) {
            return Err("對局編號不正確".into());
        }
        let text = std::fs::read_to_string(self.path(id)).map_err(|_| "找不到這場對局")?;
        let record = serde_json::from_str(&text).map_err(|e| format!("對局存檔損毀：{e}"))?;
        let session = Session::restore(record)?;
        self.sessions.insert(id.into(), session.clone());
        Ok(session)
    }

    /// 先寫暫存檔再取代，中途關閉也不會壞檔。
    fn store(&mut self, session: Session) -> Result<View, String> {
        let failed = |e: std::io::Error| format!("無法儲存對局：{e}");
        let path = self.path(&session.record.id);
        let text = serde_json::to_string(&session.record).expect("存檔都能轉成 JSON");
        std::fs::create_dir_all(&self.folder).map_err(failed)?;
        std::fs::write(path.with_extension("tmp"), text).map_err(failed)?;
        std::fs::rename(path.with_extension("tmp"), &path).map_err(failed)?;
        let view = session.view();
        self.sessions.insert(session.record.id.clone(), session);
        Ok(view)
    }

    fn path(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }
}

fn begin(table: Match, seed: u32) -> Played {
    Played {
        before: table,
        start: table.deal(mix(seed, table.hands_played)),
        steps: Vec::new(),
    }
}

impl Session {
    fn restore(record: Record) -> Result<Self, String> {
        let mut table = Match::new(Rules::default(), (record.seed % 4) as u8);
        let mut played = begin(table, record.seed);
        for (number, actions) in record.hands.iter().enumerate() {
            if number > 0 {
                table = played.after();
            }
            played = Played::resume(table, mix(record.seed, table.hands_played), actions)?;
        }
        Ok(Self { record, played })
    }

    fn hand_index(&self) -> usize {
        self.record.hands.len() - 1
    }

    fn apply(&self, action: Action) -> Result<Self, String> {
        let game = self.played.last();
        let mut next = self.clone();
        let hand = next.record.hands.last_mut();
        hand.ok_or("對局存檔沒有任何一局")?
            .push(action_index(game, action));
        next.played.steps.push((action, game.apply(action)?));
        Ok(next)
    }

    /// 讓電腦一直打，直到輪到真人或這局結束。
    fn run(self, opponents: &mut Opponents) -> Result<Self, String> {
        let mut session = self;
        while let Some(seat) = session.played.last().actor().filter(|&s| s != HUMAN) {
            let who = &session.record.opponents[seat - 1];
            let action = opponents.choose(who, session.played.last())?;
            session = session.apply(action)?;
        }
        Ok(session)
    }

    fn next(&self) -> Result<Self, String> {
        let table = self.played.after();
        if table.finished() {
            return Err("這一將已經打完".into());
        }
        let mut record = self.record.clone();
        record.hands.push(Vec::new());
        Ok(Self {
            played: begin(table, record.seed),
            record,
        })
    }

    fn view(&self) -> View {
        let over = self.played.last().result().is_some();
        View {
            id: self.record.id.clone(),
            opponents: self.record.opponents.clone(),
            hand_index: self.hand_index(),
            turn: self.played.steps.len(),
            hand: HandInfo::new(&self.played.before),
            // 打完後攤開每家每一步的手牌，方便看 AI 解說
            frames: frames(&self.played, (!over).then_some(HUMAN)),
            choices: choices(self.played.last()),
            result: over.then(|| ResultView::new(&self.played)),
            match_over: over && self.played.after().finished(),
        }
    }
}

fn choices(game: &Game) -> Vec<Choice> {
    if game.actor() != Some(HUMAN) {
        return Vec::new();
    }
    let legal = game.legal_actions();
    legal.iter().map(|&action| describe(game, action)).collect()
}

fn describe(game: &Game, action: Action) -> Choice {
    let offered = match *game.phase() {
        Phase::Claim { tile, .. } => vec![tile],
        _ => Vec::new(),
    };
    let (kind, tiles) = match action {
        Action::Discard(tile) => ("discard", vec![tile]),
        Action::ConcealedKan(tile) | Action::AddedKan(tile) => ("kan", vec![tile]),
        Action::Chi(start) => ("chi", vec![start, start + 1, start + 2]),
        Action::Pon => ("pon", offered.clone()),
        Action::OpenKan => ("kan", offered),
        Action::Win => ("win", offered),
        Action::Pass => ("pass", Vec::new()),
    };
    Choice {
        index: action_index(game, action),
        kind,
        tiles,
    }
}
