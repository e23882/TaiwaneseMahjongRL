//! 網址對應。與連線無關，方便測試。
use crate::finder;
use crate::live;
use crate::opponents;
use crate::play::Room;
use crate::replay::{Replay, Summary};
use crate::simulate::{play_match, reproduce, HandId};
use crate::training;
use serde::de::DeserializeOwned;
use serde::Serialize;

pub struct Reply {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const JS: &str = "text/javascript; charset=utf-8";
const JSON: &str = "application/json; charset=utf-8";

pub fn handle(url: &str) -> Reply {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let query = Query(query);
    let answer = match path {
        "/" => return asset(HTML, include_str!("../web/live.html")),
        "/live.css" => return asset(CSS, include_str!("../web/live.css")),
        "/live.js" => return asset(JS, include_str!("../web/live.js")),
        "/wall.js" => return asset(JS, include_str!("../web/wall.js")),
        "/replay" => return asset(HTML, include_str!("../web/index.html")),
        "/style.css" => return asset(CSS, include_str!("../web/style.css")),
        "/app.js" => return asset(JS, include_str!("../web/app.js")),
        "/tiles.js" => return asset(JS, include_str!("../web/tiles.js")),
        "/training" => return asset(HTML, include_str!("../web/training.html")),
        "/training.css" => return asset(CSS, include_str!("../web/training.css")),
        "/training.js" => return asset(JS, include_str!("../web/training.js")),
        "/chart.js" => return asset(JS, include_str!("../web/chart.js")),
        "/play" => return asset(HTML, include_str!("../web/play.html")),
        "/play.css" => return asset(CSS, include_str!("../web/play.css")),
        "/play.js" => return asset(JS, include_str!("../web/play.js")),
        "/board.js" => return asset(JS, include_str!("../web/board.js")),
        "/advice.js" => return asset(JS, include_str!("../web/advice.js")),
        "/api/live" => query
            .text("since")
            .map_or(Ok(0.0), |t| {
                t.parse().map_err(|_| "參數 since 必須是數字".to_string())
            })
            .and_then(|since| live::overview(&training::folder(), since))
            .map(|view| json(200, &view)),
        "/api/live/table" => query
            .number("index")
            .and_then(|index| live::table(&training::folder(), index as usize))
            .map(|view| json(200, &view)),
        "/api/versions" => opponents::versions(&training::folder()).map(|v| json(200, &v)),
        "/api/training" => training::load(&training::folder()).map(|data| json(200, &data)),
        "/api/topics" => Ok(json(200, &finder::topics())),
        "/api/match" => summaries(&query),
        "/api/replay" => replay(&query),
        "/api/find" => find(&query),
        _ => return error(404, "沒有這個頁面"),
    };
    answer.unwrap_or_else(|message| error(400, &message))
}

/// 真人下場的對局。不是這類網址時為 None。
pub fn handle_play(room: &mut Room, url: &str, body: Option<&[u8]>) -> Option<Reply> {
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let ok = |view| json(200, &view);
    let answer = match (path, body) {
        ("/api/play", None) => Query(query)
            .text("id")
            .ok_or_else(|| "缺少參數 id".to_string())
            .and_then(|id| room.view(id))
            .map(ok),
        ("/api/play/new", Some(body)) => parse(body).and_then(|r| room.create(r)).map(ok),
        ("/api/play/act", Some(body)) => parse(body).and_then(|r| room.act(r)).map(ok),
        ("/api/play/next", Some(body)) => parse(body).and_then(|r| room.next_hand(r)).map(ok),
        ("/api/play/explain", Some(body)) => parse(body)
            .and_then(|r| room.explain(r))
            .map(|e| json(200, &e)),
        _ => return None,
    };
    Some(answer.unwrap_or_else(|message| error(400, &message)))
}

fn parse<T: DeserializeOwned>(body: &[u8]) -> Result<T, String> {
    serde_json::from_slice(body).map_err(|e| format!("送出的資料格式不正確：{e}"))
}

fn summaries(query: &Query) -> Result<Reply, String> {
    let hands: Vec<Summary> = play_match(query.number("seed")?)
        .map(|played| Summary::new(&played))
        .collect();
    Ok(json(200, &hands))
}

fn replay(query: &Query) -> Result<Reply, String> {
    let seed = query.number("seed")?;
    let id = match query.text("rig") {
        Some(what) => HandId::Rig {
            what: what.into(),
            seed,
        },
        None => HandId::Match {
            seed,
            hand: query.number("hand")?,
        },
    };
    let played = reproduce(&id)?;
    Ok(json(200, &Replay::new(id, &played)))
}

fn find(query: &Query) -> Result<Reply, String> {
    let what = query.text("what").ok_or("缺少參數 what")?;
    Ok(match finder::find(what, query.number("from")?)? {
        Some(id) => json(200, &id),
        None => error(404, "找了很多局都沒有出現，請換一個牌型"),
    })
}

/// 參數只有數字與英文鍵，不需要解碼。
struct Query<'a>(&'a str);

impl Query<'_> {
    fn text(&self, key: &str) -> Option<&str> {
        let mut pairs = self.0.split('&').filter_map(|pair| pair.split_once('='));
        pairs.find(|(name, _)| *name == key).map(|(_, value)| value)
    }

    fn number(&self, key: &str) -> Result<u32, String> {
        let text = self.text(key).ok_or_else(|| format!("缺少參數 {key}"))?;
        text.parse()
            .map_err(|_| format!("參數 {key} 必須是 0 到 {} 的整數", u32::MAX))
    }
}

fn asset(content_type: &'static str, text: &str) -> Reply {
    Reply {
        status: 200,
        content_type,
        body: text.into(),
    }
}

fn json(status: u16, value: &impl Serialize) -> Reply {
    Reply {
        status,
        content_type: JSON,
        body: serde_json::to_vec(value).expect("資料都能轉成 JSON"),
    }
}

pub fn error(status: u16, message: &str) -> Reply {
    json(status, &serde_json::json!({ "error": message }))
}
