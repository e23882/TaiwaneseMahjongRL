//! 訓練狀態頁的資料整理。
use playground::training::{load, summarize, State};
use serde_json::{json, Value};

fn rows(n: usize) -> Vec<Value> {
    let row = |i: usize| {
        json!({"time": 1000.0 + i as f64, "iteration": i, "stage": "practice",
        "draw_rate": i as f64, "play_seconds": 10.0, "update_seconds": 30.0})
    };
    (1..=n).map(row).collect()
}

#[test]
fn state_follows_the_latest_record() {
    let state = |n, paused, now| summarize(rows(n), vec![], paused, now).state;
    assert_eq!(state(0, false, 0.0), State::Empty);
    assert_eq!(state(5, false, 1100.0), State::Running);
    assert_eq!(state(5, false, 9000.0), State::Stopped);
    assert_eq!(state(5, true, 1100.0), State::Paused);
    assert_eq!(
        summarize(rows(5), vec![], false, 1100.0).round_seconds,
        Some(40.0)
    );
}

#[test]
fn long_histories_are_averaged() {
    let mut metrics = rows(900);
    metrics[1]["greedy_points"] = json!(-50.0);
    let data = summarize(metrics, vec![], false, 2000.0);
    assert_eq!(data.points.len(), 300);
    assert_eq!(data.points[0]["draw_rate"], 2.0);
    assert_eq!(data.points[0]["iteration"], 3);
    assert_eq!(data.points[0]["stage"], "practice");
    assert_eq!(
        data.points[0]["greedy_points"], -50.0,
        "只有部分輪次有的數值不可被稀釋"
    );
    assert_eq!(data.recent[0]["iteration"], 900);
}

#[test]
fn half_written_lines_are_skipped() {
    let folder = std::env::temp_dir().join(format!("mahjong-training-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    assert_eq!(load(&folder).unwrap().state, State::Empty);
    std::fs::write(
        folder.join("metrics.jsonl"),
        "{\"iteration\": 1, \"time\": 5}\n{\"iterat",
    )
    .unwrap();
    let data = load(&folder).unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(data.points.len(), 1);
}

#[test]
fn opponent_pool_is_shown_and_half_written_files_are_ignored() {
    let folder = std::env::temp_dir().join(format!("mahjong-pool-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    assert!(load(&folder).unwrap().pool.is_empty());
    let pool = json!([{"name": "snapshots/0000001", "hands": 2300, "points": 41.5, "chance": 1.0}]);
    std::fs::write(folder.join("pool.json"), pool.to_string()).unwrap();
    let shown = load(&folder).unwrap().pool;
    std::fs::write(folder.join("pool.json"), "[{\"name\": ").unwrap();
    let broken = load(&folder).unwrap().pool;
    std::fs::remove_dir_all(&folder).unwrap();
    assert_eq!(shown, pool.as_array().unwrap().clone());
    assert!(broken.is_empty());
}
