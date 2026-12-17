//! 重播內容與牌型搜尋。
use playground::finder::{find, topics};
use playground::replay::{Frame, Replay};
use playground::routes::handle;
use playground::simulate::{play_match, reproduce, HandId};

fn replay(id: &HandId) -> Replay {
    Replay::new(id.clone(), &reproduce(id).unwrap())
}

fn body(url: &str) -> serde_json::Value {
    serde_json::from_slice(&handle(url).body).unwrap()
}

/// 四家都看得到，所以每一格的牌都能完整清點。
fn check(frame: &Frame) {
    let mut seen = [0u8; 42];
    for seat in &frame.seats {
        let melded = seat.melds.iter().flat_map(|m| &m.tiles);
        for &tile in seat
            .hand
            .iter()
            .chain(&seat.drawn)
            .chain(melded)
            .chain(&seat.flowers)
        {
            seen[tile as usize] += 1;
        }
    }
    for discard in frame.discards.iter().filter(|d| !d.claimed) {
        seen[discard.tile as usize] += 1;
    }
    assert!(seen
        .iter()
        .enumerate()
        .all(|(t, &n)| n <= if t < 34 { 4 } else { 1 }));
}

#[test]
fn replays_are_reproducible_and_consistent() {
    for seed in 0..20 {
        for (hand, played) in play_match(seed).enumerate() {
            let id = HandId::Match {
                seed,
                hand: hand as u32,
            };
            let again = replay(&id);
            again.frames.iter().for_each(check);
            assert!(again.frames.iter().all(|f| !f.log.is_empty()));
            assert_eq!(
                again.result.payments,
                played.last().result().unwrap().payments
            );
        }
    }
}

#[test]
fn scores_carry_over_between_hands() {
    let hands: Vec<_> = play_match(3).collect();
    assert!(hands.len() >= 16);
    for pair in hands.windows(2) {
        assert_eq!(pair[0].after(), pair[1].before);
    }
    assert!(hands.last().unwrap().after().finished());
}

#[test]
fn every_topic_can_be_found() {
    for topic in topics() {
        let id = find(topic.key, 0)
            .unwrap()
            .unwrap_or_else(|| panic!("找不到 {}", topic.label));
        let found = replay(&id);
        assert_eq!(matches!(id, HandId::Rig { .. }), topic.rigged);
        if topic.group == "台數" {
            assert!(
                found.result.items.iter().any(|i| i.label == topic.label),
                "{}",
                topic.label
            );
        }
    }
}

#[test]
fn payments_match_the_shown_formula() {
    for (hand, played) in play_match(5).enumerate() {
        let r = replay(&HandId::Match {
            seed: 5,
            hand: hand as u32,
        })
        .result;
        let dealer = played.before.dealer as usize;
        let Some(winner) = r.winner else { continue };
        assert_eq!(
            r.hand_tai,
            r.items.iter().map(|i| i.tai as i32).sum::<i32>()
        );
        for seat in (0..4).filter(|&s| r.payments[s] < 0) {
            let extra = if seat == dealer || winner == dealer {
                r.dealer_tai
            } else {
                0
            };
            assert_eq!(-r.payments[seat], r.base + r.per_tai * (r.hand_tai + extra));
        }
    }
}

#[test]
fn routes_answer_and_validate() {
    assert_eq!(handle("/").status, 200);
    assert_eq!(handle("/nope").status, 404);
    assert!(body("/api/match?seed=1").as_array().unwrap().len() >= 16);
    assert_eq!(body("/api/replay?seed=1&hand=0")["id"]["type"], "match");
    assert_eq!(body("/api/replay?rig=heaven&seed=1")["id"]["type"], "rig");
    for bad in [
        "/api/match",
        "/api/match?seed=-1",
        "/api/match?seed=abc",
        "/api/replay?seed=1&hand=9999",
        "/api/replay?rig=dragon&seed=1",
        "/api/find?what=nope&from=0",
    ] {
        assert_eq!(handle(bad).status, 400, "{bad}");
        assert!(body(bad)["error"].is_string());
    }
}
