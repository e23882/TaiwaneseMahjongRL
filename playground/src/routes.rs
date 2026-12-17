//! 網址對應。與連線無關，方便測試。
use crate::finder;
use crate::replay::{Replay, Summary};
use crate::simulate::{play_match, reproduce, HandId};
use crate::training;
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
        "/" => return asset(HTML, include_str!("../web/index.html")),
        "/style.css" => return asset(CSS, include_str!("../web/style.css")),
        "/app.js" => return asset(JS, include_str!("../web/app.js")),
        "/tiles.js" => return asset(JS, include_str!("../web/tiles.js")),
        "/training" => return asset(HTML, include_str!("../web/training.html")),
        "/training.css" => return asset(CSS, include_str!("../web/training.css")),
        "/training.js" => return asset(JS, include_str!("../web/training.js")),
        "/chart.js" => return asset(JS, include_str!("../web/chart.js")),
        "/api/training" => training::load(&training::folder()).map(|data| json(200, &data)),
        "/api/topics" => Ok(json(200, &finder::topics())),
        "/api/match" => summaries(&query),
        "/api/replay" => replay(&query),
        "/api/find" => find(&query),
        _ => return error(404, "沒有這個頁面"),
    };
    answer.unwrap_or_else(|message| error(400, &message))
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

fn error(status: u16, message: &str) -> Reply {
    json(status, &serde_json::json!({ "error": message }))
}
