//! 讀取訓練紀錄，整理成狀態頁的資料。只讀不寫，不影響訓練。
use serde::Serialize;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// 圖上最多的點數；紀錄更多時，相鄰幾輪取平均。
const MAX_POINTS: usize = 300;
const RECENT: usize = 20;
/// 這麼久沒有新紀錄，就視為沒有在訓練。至少等於平常一輪的三倍。
const STALE_SECONDS: f64 = 600.0;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    Paused,
    Stopped,
    /// 還沒有任何紀錄。
    Empty,
}

#[derive(Serialize)]
pub struct Training {
    pub state: State,
    /// 距離上一輪完成的秒數。
    pub age_seconds: Option<f64>,
    /// 最近幾輪平均一輪的秒數。
    pub round_seconds: Option<f64>,
    pub points: Vec<Value>,
    pub recent: Vec<Value>,
    pub evals: Vec<Value>,
    /// 對手池：每個舊版本與 exploiter 的成績與被挑中的機率。
    pub pool: Vec<Value>,
}

/// 訓練資料夾；測試時可用環境變數 `MAHJONG_RUN` 指到別處。
pub fn folder() -> PathBuf {
    if let Some(run) = std::env::var_os("MAHJONG_RUN") {
        return run.into();
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../runs/main")
}

pub fn load(folder: &Path) -> Result<Training, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("系統時間不正確：{e}"))?;
    let metrics = read(&folder.join("metrics.jsonl"))?;
    let evals = read(&folder.join("eval.jsonl"))?;
    let paused = folder.join("PAUSE").exists();
    let pool = read_pool(&folder.join("pool.json"))?;
    let summary = summarize(metrics, evals, paused, now.as_secs_f64());
    Ok(Training { pool, ..summary })
}

/// 訓練程式每輪整份重寫；還沒有或正在寫入時視為空的。
fn read_pool(path: &Path) -> Result<Vec<Value>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("讀不到對手池：{e}"))?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

/// 檔案還不存在視為沒有紀錄；寫到一半的最後一行略過。
pub(crate) fn read(path: &Path) -> Result<Vec<Value>, String> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("讀不到訓練紀錄：{e}"))?;
    let rows = text
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok());
    Ok(rows.collect())
}

pub fn summarize(metrics: Vec<Value>, evals: Vec<Value>, paused: bool, now: f64) -> Training {
    let recent: Vec<Value> = metrics.iter().rev().take(RECENT).cloned().collect();
    let age_seconds = recent
        .first()
        .and_then(|r| r["time"].as_f64())
        .map(|t| now - t);
    let spans: Vec<f64> = recent
        .iter()
        .filter_map(|r| Some(r["play_seconds"].as_f64()? + r["update_seconds"].as_f64()?))
        .collect();
    let round_seconds = (!spans.is_empty()).then(|| spans.iter().sum::<f64>() / spans.len() as f64);
    let patience = STALE_SECONDS.max(round_seconds.unwrap_or(0.0) * 3.0);
    let state = match age_seconds {
        _ if paused => State::Paused,
        None => State::Empty,
        Some(age) if age <= patience => State::Running,
        Some(_) => State::Stopped,
    };
    let size = metrics.len().div_ceil(MAX_POINTS).max(1);
    Training {
        state,
        age_seconds,
        round_seconds,
        points: metrics.chunks(size).map(average).collect(),
        recent,
        evals,
        pool: Vec::new(),
    }
}

/// 數值取平均，缺的輪次不計；其他欄位與累計值用最後一輪的。
fn average(rows: &[Value]) -> Value {
    let last = rows
        .last()
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let cumulative = ["time", "iteration", "hours", "total_hands"];
    let keys: std::collections::BTreeSet<&String> = rows
        .iter()
        .filter_map(Value::as_object)
        .flat_map(Map::keys)
        .collect();
    let merged = keys.into_iter().map(|key| {
        let numbers: Vec<f64> = rows
            .iter()
            .filter_map(|r| r[key.as_str()].as_f64())
            .collect();
        let value = if numbers.is_empty() || cumulative.contains(&key.as_str()) {
            last.get(key).cloned().unwrap_or(Value::Null)
        } else {
            (numbers.iter().sum::<f64>() / numbers.len() as f64).into()
        };
        (key.clone(), value)
    });
    Value::Object(merged.collect())
}
