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
    let playing = frames.len() - !view["result"].is_null() as usize;
    for frame in &frames[..playing] {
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
