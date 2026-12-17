//! 大量隨機對局：無論怎麼打，牌張守恆、點數總和為零、合法動作都能執行。
use mahjong_engine::bots::{greedy, random};
use mahjong_engine::game::{Game, Phase, Setup};
use mahjong_engine::meld::MeldKind;
use mahjong_engine::rules::Rules;

fn check(g: &Game) {
    // 加槓等待搶槓時，那張牌暫時不在任何人手上
    let pending = match *g.phase() {
        Phase::Claim {
            rob: true,
            from,
            tile,
            ..
        } => Some((from as usize, tile as usize)),
        _ => None,
    };
    for seat in 0..4 {
        let concealed: usize = g.hand(seat).iter().map(|&c| c as usize).sum();
        let held = pending.is_some_and(|p| p.0 == seat) as usize;
        let total = concealed + held + 3 * g.melds(seat).len();
        assert!((16..=17).contains(&total), "座位 {seat} 有 {total} 張");
    }
    let mut seen = g.remaining_wall().fold([0u8; 42], |mut all, t| {
        all[t as usize] += 1;
        all
    });
    for seat in 0..4 {
        for (kind, count) in g.hand(seat).iter().enumerate() {
            seen[kind] += count;
        }
        for meld in g.melds(seat) {
            for tile in meld.tiles() {
                seen[tile as usize] += 1;
            }
        }
        for flower in 0..8 {
            seen[34 + flower] += g.flowers(seat) >> flower & 1;
        }
    }
    for d in g.discards() {
        if !d.claimed {
            seen[d.tile as usize] += 1;
        }
    }
    if let Some((_, tile)) = pending {
        seen[tile] += 1;
    }
    for (kind, count) in seen.iter().enumerate() {
        assert_eq!(
            *count,
            if kind < 34 { 4 } else { 1 },
            "第 {kind} 種牌不守恆"
        );
    }
}

fn play(
    seed: u64,
    bot: impl Fn(&Game, &mut fastrand::Rng) -> mahjong_engine::game::Action,
) -> Game {
    let mut rng = fastrand::Rng::with_seed(seed);
    let setup = Setup {
        dealer: (seed % 4) as u8,
        round_wind: (seed / 4 % 4) as u8,
        streak: (seed % 3) as u32,
    };
    let mut g = Game::new(Rules::default(), setup, seed);
    while g.result().is_none() {
        check(&g);
        for &action in g.legal_actions().iter() {
            assert!(g.apply(action).is_ok(), "{action:?}");
        }
        g = g.apply(bot(&g, &mut rng)).unwrap();
    }
    let r = g.result().unwrap();
    assert_eq!(r.payments.iter().sum::<i32>(), 0);
    if let Some(w) = r.winner {
        assert!(r.payments[w] >= 100);
    }
    g
}

#[test]
fn random_play_keeps_invariants() {
    for seed in 0..2000 {
        play(seed, random);
    }
}

#[test]
fn greedy_play_keeps_invariants_and_wins() {
    let mut wins = 0;
    let mut kans = 0;
    for seed in 0..2000 {
        let g = play(seed, greedy);
        wins += g.result().unwrap().winner.is_some() as u32;
        kans += (0..4)
            .flat_map(|s| g.melds(s).to_vec())
            .filter(|m| m.kind != MeldKind::Chi && m.kind != MeldKind::Pon)
            .count();
    }
    assert!(wins > 1000, "2000 局只胡 {wins} 局");
    assert!(kans > 0);
}

#[test]
fn same_seed_gives_same_game() {
    let (a, b) = (play(7, greedy), play(7, greedy));
    assert_eq!(a.result(), b.result());
    assert_eq!(a.discards(), b.discards());
}
