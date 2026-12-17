//! 觀看訓練中的牌桌。
use mahjong_engine::bots::greedy;
use mahjong_engine::features::action_index;
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::Rules;
use playground::live::{overview, table};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const DEAL_SEED: u64 = u64::MAX - 5;

/// 與訓練程式相同格式的一桌，最多打 `limit` 步。
fn saved_table(limit: usize, done: bool) -> Value {
    let table = Match {
        round_wind: 2,
        streak: 3,
        scores: [100, -100, 0, 0],
        hands_played: 12,
        ..Match::new(Rules::default(), 1)
    };
    let mut rng = fastrand::Rng::with_seed(4);
    let mut game = table.deal(DEAL_SEED);
    let mut actions = Vec::new();
    while game.result().is_none() && actions.len() < limit {
        let action = greedy(&game, &mut rng);
        actions.push(action_index(&game, action));
        game = game.apply(action).unwrap();
    }
    json!([
        done,
        2,
        1,
        3,
        table.scores,
        12,
        DEAL_SEED,
        actions,
        [0, 3, 5]
    ])
}

struct Run(PathBuf);

impl Run {
    fn new(name: &str, phase: &str, age: f64) -> Self {
        let folder =
            std::env::temp_dir().join(format!("mahjong-live-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs_f64();
        let data = json!({
            "iteration": 9, "stage": "match", "time": now - age, "phase": phase,
            "old_seats": [[false, true, false, false], [false, false, false, false]],
            "tables": [saved_table(20, false), saved_table(usize::MAX, true)],
        });
        std::fs::write(folder.join("live.json"), data.to_string()).unwrap();
        Self(folder)
    }
    fn overview(&self, since: f64) -> Value {
        serde_json::to_value(overview(&self.0, since).unwrap()).unwrap()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn tables_are_rebuilt_from_seeds_and_actions() {
    let run = Run::new("rebuild", "play", 0.0);
    let view = run.overview(0.0);
    assert!(run.0.join("WATCHING").exists(), "要讓訓練程式知道有人在看");
    let playing = &view["tables"][0];
    assert_eq!(playing["hand_number"], 13);
    assert_eq!(
        playing["last"],
        json!({ "outcome": "自摸", "winner": 3, "tai": 5 })
    );
    for seat in 0..4 {
        let hand = playing["hands"][seat].as_array().unwrap().len();
        let melds = playing["melds"][seat].as_array().unwrap().len();
        assert!((16..=17).contains(&(hand + 3 * melds)));
    }
    assert_eq!(view["tables"][1]["done"], true);
    let since = view["time"].as_f64().unwrap();
    assert_eq!(
        run.overview(since)["tables"],
        Value::Null,
        "沒有變化時不重送"
    );

    let detail = serde_json::to_value(table(&run.0, 0).unwrap()).unwrap();
    assert_eq!(
        (&detail["round_wind"], &detail["streak"]),
        (&json!(2), &json!(3))
    );
    assert_eq!(detail["old_seats"][1], true);
    assert_eq!(detail["result"], Value::Null);
    let last = detail["frames"].as_array().unwrap().last().unwrap();
    assert_eq!(last["draws_left"], playing["draws_left"]);
    let over = serde_json::to_value(table(&run.0, 1).unwrap()).unwrap();
    assert!(over["result"]["outcome"].is_string());
    assert!(table(&run.0, 2).is_err());
}

#[test]
fn phase_tells_whether_training_is_alive() {
    let phase = |name, phase, age| Run::new(name, phase, age).overview(0.0)["phase"].clone();
    assert_eq!(phase("a", "play", 1.0), "play");
    assert_eq!(phase("b", "play", 60.0), "stopped");
    assert_eq!(phase("c", "learn", 60.0), "learn");
    assert_eq!(phase("d", "learn", 5000.0), "stopped");
}

#[test]
fn watching_is_announced_every_time() {
    let run = Run::new("watching", "play", 0.0);
    let touched = || {
        run.overview(0.0);
        let file = std::fs::metadata(run.0.join("WATCHING")).unwrap();
        file.modified().unwrap()
    };
    let first = touched();
    std::thread::sleep(std::time::Duration::from_millis(50));
    assert!(touched() > first);
}
