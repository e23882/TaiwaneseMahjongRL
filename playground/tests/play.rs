//! 真人下場：能打完一將、看不到別家手牌、存檔可接續。
use playground::opponents::SIMPLE;
use playground::play::{Room, HUMAN};
use playground::routes::handle_play;
use serde_json::{json, Value};
use std::path::PathBuf;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let name = format!("mahjong-play-{name}-{}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
    fn room(&self) -> Room {
        Room::new(self.0.join("none"), self.0.clone())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn post(room: &mut Room, path: &str, body: Value) -> (u16, Value) {
    let body = serde_json::to_vec(&body).unwrap();
    let reply = handle_play(room, path, Some(&body)).unwrap();
    (reply.status, serde_json::from_slice(&reply.body).unwrap())
}

fn load(room: &mut Room, view: &Value) -> Value {
    let url = format!("/api/play?id={}", view["id"].as_str().unwrap());
    let reply = handle_play(room, &url, None).unwrap();
    serde_json::from_slice(&reply.body).unwrap()
}

fn start(room: &mut Room) -> Value {
    let opponents = json!({ "opponents": [SIMPLE, SIMPLE, SIMPLE] });
    let (status, view) = post(room, "/api/play/new", opponents);
    assert_eq!(status, 200, "{view}");
    view
}

fn act(room: &mut Room, view: &Value, action: &Value) -> (u16, Value) {
    let body = json!({
        "id": view["id"], "hand_index": view["hand_index"], "turn": view["turn"], "action": action
    });
    post(room, "/api/play/act", body)
}

fn assert_hidden(view: &Value) {
    let frames = view["frames"].as_array().unwrap();
    if !view["result"].is_null() {
        let shown = |f: &Value| (0..4).all(|s| f["seats"][s]["hidden"] == 0);
        assert!(frames.iter().all(shown), "打完後每一步都要攤牌");
        return;
    }
    for frame in frames {
        for seat in (0..4).filter(|&s| s != HUMAN) {
            let shown = &frame["seats"][seat];
            assert_eq!(shown["hand"], json!([]));
            assert_eq!(shown["waits"], json!([]));
            assert_eq!(shown["drawn"], Value::Null);
            assert_eq!(shown["locked"], false);
            assert!(shown["hidden"].as_u64().unwrap() > 0);
            for meld in shown["melds"].as_array().unwrap() {
                assert_eq!(meld["concealed"] == true, meld["tiles"] == json!([]));
            }
        }
        for line in frame["log"].as_array().unwrap() {
            let line = line.as_str().unwrap();
            let tells = line.contains("摸 ") || line.contains("暗槓 ");
            assert!(line.starts_with('甲') || !tells, "{line}");
        }
        let actor = &frame["actor"];
        assert!(frame["offered"].is_null() || actor.is_null() || *actor == HUMAN);
    }
}

#[test]
fn a_whole_match_can_be_played() {
    let folder = Folder::new("match");
    let mut room = folder.room();
    let mut view = start(&mut room);
    let mut rng = fastrand::Rng::with_seed(7);
    loop {
        assert_hidden(&view);
        if view["result"].is_null() {
            let choices = view["choices"].as_array().unwrap();
            let win = choices.iter().find(|c| c["kind"] == "win");
            let pick = win.unwrap_or(&choices[rng.usize(..choices.len())])["index"].clone();
            let (status, next) = act(&mut room, &view, &pick);
            assert_eq!(status, 200, "{next}");
            view = next;
        } else if view["match_over"] == true {
            break;
        } else {
            let body = json!({ "id": view["id"], "hand_index": view["hand_index"] });
            let (status, next) = post(&mut room, "/api/play/next", body);
            assert_eq!(status, 200, "{next}");
            assert_eq!(next["scores_before"], view["result"]["scores_after"]);
            view = next;
        }
    }
    assert_eq!(load(&mut folder.room(), &view), view, "重開後應完全相同");
}

#[test]
fn bad_requests_change_nothing() {
    let folder = Folder::new("bad");
    let mut room = folder.room();
    let mut view = start(&mut room);
    while view["choices"].as_array().unwrap().is_empty() {
        view = start(&mut room); // 極少數在真人行動前就結束
    }
    assert_eq!(act(&mut room, &view, &json!(999)).0, 400);
    let mut stale = view.clone();
    stale["turn"] = json!(view["turn"].as_u64().unwrap() + 1);
    let legal = &view["choices"][0]["index"];
    assert_eq!(act(&mut room, &stale, legal).0, 400);
    let early = json!({ "id": view["id"], "hand_index": 0 });
    assert_eq!(post(&mut room, "/api/play/next", early).0, 400);
    for bad in [
        json!({ "opponents": ["9999999", SIMPLE, SIMPLE] }),
        json!({}),
    ] {
        assert_eq!(post(&mut room, "/api/play/new", bad).0, 400);
    }
    for id in ["", "..%2f..%2fx", "123"] {
        let reply = handle_play(&mut room, &format!("/api/play?id={id}"), None);
        assert_eq!(reply.unwrap().status, 400, "{id}");
    }
    assert_eq!(load(&mut room, &view), view);
}

fn explain(room: &mut Room, view: &Value, turn: u64) -> (u16, Value) {
    let body = json!({ "id": view["id"], "hand_index": view["hand_index"], "turn": turn });
    post(room, "/api/play/explain", body)
}

/// 開一場輪到真人的對局。
fn waiting(room: &mut Room) -> Value {
    loop {
        let view = start(room);
        if !view["choices"].as_array().unwrap().is_empty() {
            return view;
        }
    }
}

/// 某一格是電腦做的決定時，回傳那一步。
fn computer_step(view: &Value) -> Option<u64> {
    let frames = view["frames"].as_array().unwrap();
    let steps = frames.iter().filter_map(|f| f["step"].as_u64());
    steps.into_iter().find(|&step| {
        let line = frames.iter().find(|f| f["step"] == step).unwrap()["log"][0]
            .as_str()
            .unwrap();
        !line.starts_with('甲')
    })
}

#[test]
fn computer_thoughts_stay_hidden_until_the_hand_ends() {
    let folder = Folder::new("secret");
    let mut room = folder.room();
    let view = waiting(&mut room);
    if let Some(step) = computer_step(&view) {
        let (status, reply) = explain(&mut room, &view, step);
        assert_eq!(status, 400);
        assert!(reply["error"].as_str().unwrap().contains("打完"), "{reply}");
    }
    let (status, reply) = explain(&mut room, &view, view["turn"].as_u64().unwrap());
    assert_eq!(status, 400, "還沒有訓練版本時要說明原因");
    assert!(
        reply["error"].as_str().unwrap().contains("訓練版本"),
        "{reply}"
    );
    let mut other = view.clone();
    other["hand_index"] = json!(1);
    assert_eq!(explain(&mut room, &other, 0).0, 400);
    assert_eq!(explain(&mut room, &view, 99999).0, 400);
}

/// 用訓練程式存一個極小的 AI 版本；沒有安裝訓練環境時回傳 false。
fn save_tiny_version(run: &std::path::Path) -> bool {
    let trainer = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../trainer");
    let python = trainer.join(".venv/Scripts/python.exe");
    if !python.exists() {
        eprintln!("略過：沒有 trainer/.venv");
        return false;
    }
    let script = "import sys; from pathlib import Path; from mahjong_rl import storage; \
        from mahjong_rl.model import Actor; m = {'channels': 8, 'blocks': 1}; \
        storage.save(Path(sys.argv[1]), {'model': m, 'actor': Actor(**m).state_dict()})";
    let status = std::process::Command::new(python)
        .args(["-c", script])
        .arg(run.join("snapshots/0000007.pt"))
        .current_dir(&trainer)
        .env("CUDA_VISIBLE_DEVICES", "-1")
        .status()
        .unwrap();
    assert!(status.success());
    true
}

#[test]
fn ai_explains_your_choices_now_and_everyone_after_the_hand() {
    let folder = Folder::new("explain");
    let run = folder.0.join("none");
    if !save_tiny_version(&run) {
        return;
    }
    let mut room = folder.room();
    let mut view = waiting(&mut room);
    let (status, now) = explain(&mut room, &view, view["turn"].as_u64().unwrap());
    assert_eq!(status, 200, "{now}");
    assert_eq!(
        (now["seat"].as_u64(), &now["version"]),
        (Some(0), &json!("0000007"))
    );
    assert_eq!(now["chosen"], Value::Null);
    let options = now["options"].as_array().unwrap();
    let mut offered: Vec<u64> = options
        .iter()
        .map(|o| o["index"].as_u64().unwrap())
        .collect();
    let mut legal: Vec<u64> = view["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["index"].as_u64().unwrap())
        .collect();
    offered.sort();
    legal.sort();
    assert_eq!(offered, legal);
    let total: f64 = options
        .iter()
        .map(|o| o["probability"].as_f64().unwrap())
        .sum();
    assert!((total - 1.0).abs() < 1e-4, "{total}");

    while view["result"].is_null() {
        let pick = view["choices"][0]["index"].clone();
        view = act(&mut room, &view, &pick).1;
    }
    let step = computer_step(&view).expect("電腦至少做過一次決定");
    let (status, past) = explain(&mut room, &view, step);
    assert_eq!(status, 200, "{past}");
    assert_ne!(past["seat"], HUMAN);
    assert_eq!(past["own"], false, "簡單玩家的位置改由 AI 解說");
    let chosen = past["chosen"].as_u64().unwrap();
    assert!(past["options"]
        .as_array()
        .unwrap()
        .iter()
        .any(|o| o["index"] == chosen));
}
