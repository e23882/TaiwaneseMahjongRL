//! 神經網路輸入：不洩漏別家手牌，動作編號可以還原。
mod common;
use common::{game, run, t};
use mahjong_engine::bots::{greedy, random};
use mahjong_engine::features::*;
use mahjong_engine::game::{Action as A, Game, Setup};
use mahjong_engine::rules::Rules;
use mahjong_engine::tiles::{Tile, KINDS};

fn encoded(g: &Game) -> (Vec<u8>, Vec<f32>) {
    let (mut planes, mut scalars) = (vec![0; PLANES * KINDS], vec![0.0; SCALARS]);
    encode(g, &mut planes, &mut scalars);
    (planes, scalars)
}

#[test]
fn hidden_tiles_do_not_change_the_input() {
    // 莊家視角：把別家暗手與牌牆整個重洗，輸入必須完全相同
    let hand = "147m147p147s1234567z";
    let setup = Setup {
        dealer: 0,
        round_wind: 0,
        streak: 1,
    };
    let mut rng = fastrand::Rng::with_seed(3);
    let wall = common::stacked(
        [
            hand,
            "258m258p258s1234567z",
            "369m369p369s1234567z",
            "147m258p369s1234567z",
        ],
        "9m",
        "",
    );
    let mut inputs = Vec::new();
    for _ in 0..20 {
        let mut mixed: Vec<Tile> = wall.to_vec();
        // 花牌會公開，所以只重洗非花牌；莊家的 16 張與第一張摸牌不動
        let hidden: Vec<usize> = (16..144).filter(|&i| i != 64 && wall[i] < 34).collect();
        let mut tiles: Vec<Tile> = hidden.iter().map(|&i| wall[i]).collect();
        rng.shuffle(&mut tiles);
        hidden
            .iter()
            .zip(tiles)
            .for_each(|(&i, tile)| mixed[i] = tile);
        let g = Game::from_wall(Rules::default(), setup, mixed.try_into().unwrap()).unwrap();
        inputs.push(encoded(&g));
    }
    assert!(inputs.windows(2).all(|w| w[0] == w[1]));
}

#[test]
fn concealed_kans_of_others_stay_hidden() {
    let hands = |kan: &str| format!("{kan}47m2468p258s123z");
    let view = |kan: &str, tile: &str| {
        let own = hands(kan);
        let g = game(
            [
                &own,
                "2258m1379p147s23377z",
                "369m2468p258s445566z",
                "369m2357p258s112344z",
            ],
            "7z8m",
            "9s",
        );
        let g = run(
            g,
            &[(0, A::ConcealedKan(t(tile))), (0, A::Discard(t("9s")))],
        );
        let mut g = g;
        while g.actor() != Some(1) {
            g = g.apply(A::Pass).unwrap();
        }
        encoded(&g)
    };
    assert!(
        view("1111m", "1m") == view("3333s", "3s"),
        "暗槓的牌種影響了別家的輸入"
    );
}

#[test]
fn every_legal_action_round_trips() {
    for seed in 0..300u64 {
        let mut rng = fastrand::Rng::with_seed(seed);
        let setup = Setup {
            dealer: (seed % 4) as u8,
            round_wind: 1,
            streak: 2,
        };
        let mut g = Game::new(Rules::default(), setup, seed);
        while g.result().is_none() {
            let mut mask = [false; ACTIONS];
            encode_mask(&g, &mut mask);
            let legal = g.legal_actions();
            assert_eq!(
                mask.iter().filter(|&&m| m).count(),
                legal.len(),
                "編號不可重複"
            );
            for &action in legal.iter() {
                assert_eq!(
                    action_from_index(&g, action_index(&g, action)),
                    Some(action)
                );
            }
            let (planes, scalars) = encoded(&g);
            assert!(planes.iter().all(|&v| v <= 100));
            assert!(scalars.iter().all(|v| v.is_finite() && v.abs() <= 8.0));
            let (mut op, mut os) = ([0; ORACLE_PLANES * KINDS], [0.0; ORACLE_SCALARS]);
            encode_oracle(&g, &mut op, &mut os);
            g = g
                .apply(if seed % 2 == 0 {
                    greedy(&g, &mut rng)
                } else {
                    random(&g, &mut rng)
                })
                .unwrap();
        }
    }
}

#[test]
fn passed_tiles_exclude_the_one_still_pending() {
    // 莊家打 5 萬，座位 1 可以吃：對其他人而言這張還沒有結果
    let g = game(
        [
            "5m147m147p258s112233z",
            "46m2468p258s4455667z",
            "1199m369p1369s23556z",
            "369m235p58s112344z9m6s",
        ],
        "7z",
        "",
    );
    let g = run(g, &[(0, A::Discard(t("5m")))]);
    assert_eq!(g.actor(), Some(1));
    let (planes, _) = encoded(&g);
    let passed = |seat: usize| planes[(16 + seat * 6 + 5) * KINDS + t("5m") as usize];
    assert_eq!([passed(1), passed(2), passed(3)], [0, 0, 0]);
}
