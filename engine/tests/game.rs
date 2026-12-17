//! 牌局流程。座位 0 固定為莊家。
mod common;
use common::{game, run, stacked, t};
use mahjong_engine::game::{Action as A, Game, Outcome, Setup};
use mahjong_engine::match_state::Match;
use mahjong_engine::meld::MeldKind;
use mahjong_engine::rules::{Rules, TaiKind as K};

// 互不相干的爛牌，彼此幾乎吃碰不到
const JUNK0: &str = "147m147p147s1234567z";
const JUNK1: &str = "258m258p258s1234567z";
const JUNK2: &str = "369m369p369s1234567z";
/// 聽 5、8 萬的門清牌
const READY: &str = "67m111999p111999s22m";
/// 配合 READY 的爛牌：不含它用掉的牌
const J_A: &str = "147m2468p258s112233z";
const J_B: &str = "369m2468p258s445566z";
const J_C: &str = "369m2357p258s112344z";
/// 手上有一張 5 萬可打的莊家
const HAS_5M: &str = "5m147m147p258s112233z";
/// 沒有萬子順子搭子的閒家
const IDLE: &str = "38m2468p258s4455667z";

#[test]
fn dealer_starts_with_seventeen_tiles() {
    let g = game([JUNK0, JUNK1, JUNK2, "147m258p369s1234567z"], "9m", "");
    assert_eq!(g.actor(), Some(0));
    assert_eq!(g.hand(0).iter().sum::<u8>(), 17);
    assert_eq!(g.hand(1).iter().sum::<u8>(), 16);
    assert_eq!(g.draws_left(), 144 - 64 - 16 - 1);
}

#[test]
fn flowers_are_replaced_from_the_tail() {
    let g = game(
        [
            "147m147p147s123456z1f",
            JUNK1,
            JUNK2,
            "147m258p369s1234567z",
        ],
        "2f",
        "8m8p",
    );
    assert_eq!(g.flowers(0), 0b11);
    assert_eq!(g.hand(0)[t("8m") as usize], 1);
    assert_eq!(g.hand(0)[t("8p") as usize], 1);
    assert_eq!(g.draws_left(), 144 - 64 - 16 - 3);
}

#[test]
fn swap_calling_is_forbidden() {
    // 莊家打 3 萬，下家用 45 萬吃：不能打 3 萬與 6 萬
    let g = game(
        [
            "3m147p147s11223344z5z",
            "34569m258p258s12345z",
            "1178m369p369s123667z",
            "1178m369p69s4556677z",
        ],
        "9p",
        "",
    );
    let g = run(g, &[(0, A::Discard(t("3m")))]);
    let g = run(g, &[(1, A::Chi(t("3m")))]);
    let legal = g.legal_actions();
    assert!(!legal.contains(&A::Discard(t("3m"))));
    assert!(!legal.contains(&A::Discard(t("6m"))));
    assert!(legal.contains(&A::Discard(t("9m"))));
    assert!(g.apply(A::Discard(t("6m"))).is_err());
}

#[test]
fn swap_calling_limits_by_shape() {
    use mahjong_engine::game::swap_forbidden;
    let list = |start: &str, tile: &str| -> Vec<u8> {
        let mask = swap_forbidden(A::Chi(t(start)), t(tile));
        (0..34).filter(|k| mask >> k & 1 == 1).collect()
    };
    assert_eq!(list("3m", "3m"), [t("3m"), t("6m")]); // 45 吃 3
    assert_eq!(list("4m", "6m"), [t("3m"), t("6m")]); // 45 吃 6
    assert_eq!(list("3m", "4m"), [t("4m")]); // 35 吃 4
    assert_eq!(list("1m", "3m"), [t("3m")]); // 12 吃 3
    assert_eq!(list("7p", "7p"), [t("7p")]); // 89 吃 7，不可跨到索子
    assert_eq!(swap_forbidden(A::Pon, t("5z")), 1 << t("5z"));
}

#[test]
fn claim_without_a_legal_discard_is_not_offered() {
    // 下家四組副露後剩 4 張，3456 萬：吃 3 或 6 萬後只剩不能打的牌
    use mahjong_engine::game::can_discard_after;
    let hand = mahjong_engine::tiles::parse_counts("3456m").unwrap();
    assert!(!can_discard_after(&hand, A::Chi(t("3m")), t("3m")));
    let hand = mahjong_engine::tiles::parse_counts("3457m").unwrap();
    assert!(can_discard_after(&hand, A::Chi(t("3m")), t("3m")));
}

#[test]
fn nearest_seat_wins_when_two_can() {
    // 座位 1、3 都聽 5 萬
    let g = game([HAS_5M, READY, J_B, "67m222888p333777s33m"], "7z", "");
    let g = run(g, &[(0, A::Discard(t("5m"))), (1, A::Win)]);
    let r = g.result().unwrap();
    assert_eq!(
        (r.outcome, r.winner, r.payer),
        (Outcome::Discard, Some(1), Some(0))
    );
    assert_eq!(r.payments.iter().sum::<i32>(), 0);
    // 門清 1 + 四暗刻 5 + 莊家放銃 1 = 7 台
    assert_eq!(r.tai.get(K::FourConcealed), 5);
    assert_eq!(r.payments, [-(100 + 20 * 7), 240, 0, 0]);
}

#[test]
fn farther_seat_wins_when_nearest_declines() {
    let g = game([HAS_5M, READY, J_B, "67m222888p333777s33m"], "7z", "");
    let g = run(g, &[(0, A::Discard(t("5m"))), (1, A::Pass), (3, A::Win)]);
    assert_eq!(g.result().unwrap().winner, Some(3));
}

#[test]
fn drawing_a_tile_lifts_the_lock() {
    let g = game([HAS_5M, READY, IDLE, J_C], "7z7z7z", "");
    let g = run(
        g,
        &[
            (0, A::Discard(t("5m"))),
            (1, A::Pass),
            (1, A::Discard(t("7z"))),
            (2, A::Discard(t("8m"))),
        ],
    );
    assert_eq!(g.actor(), Some(1));
    assert!(g.legal_actions().contains(&A::Win));
}

#[test]
fn declining_a_win_locks_until_next_draw() {
    // 座位 2 放掉 5 萬，還沒摸牌就輪到座位 1 打 8 萬：只能吃，不能胡
    let g = game([HAS_5M, IDLE, READY, J_C], "7z7z", "");
    let g = run(
        g,
        &[
            (0, A::Discard(t("5m"))),
            (2, A::Pass),
            (1, A::Discard(t("8m"))),
        ],
    );
    assert_eq!(g.actor(), Some(2));
    assert!(g.is_locked(2));
    assert!(g.legal_actions().contains(&A::Chi(t("6m"))));
    assert!(!g.legal_actions().contains(&A::Win));
}

#[test]
fn pon_beats_chi_and_intents_stay_hidden() {
    // 座位 1 想吃 5 萬，座位 3 要碰
    let g = game(
        [
            HAS_5M,
            "46m2468p258s4455667z",
            "1199m369p1369s23556z",
            "55m369m235p58s112344z",
        ],
        "7z",
        "",
    );
    let g = run(g, &[(0, A::Discard(t("5m"))), (1, A::Chi(t("4m")))]);
    assert_eq!(g.actor(), Some(3));
    assert!(g.melds(1).is_empty());
    let g = run(g, &[(3, A::Pon)]);
    assert_eq!(g.melds(3)[0].kind, MeldKind::Pon);
    assert!(g.melds(1).is_empty());
    assert_eq!(g.actor(), Some(3));
    assert!(!g.legal_actions().contains(&A::Win));
}

/// 座位 1 碰 5 萬後摸到第四張並加槓，座位 2 聽 5、8 萬。
fn before_robbing() -> Game {
    let hands = [
        HAS_5M,
        "55m2468p258s1445566z",
        READY,
        "369m2357p258s223344z",
    ];
    let seven = A::Discard(t("7z"));
    run(
        game(hands, "7z7z7z7z5m", "8m"),
        &[
            (0, A::Discard(t("5m"))),
            (1, A::Pon),
            (2, A::Pass),
            (1, A::Discard(t("2s"))),
            (2, seven),
            (3, seven),
            (0, seven),
            (1, A::AddedKan(t("5m"))),
        ],
    )
}

#[test]
fn added_kan_can_be_robbed() {
    let g = run(before_robbing(), &[(2, A::Win)]);
    let r = g.result().unwrap();
    assert_eq!(
        (r.outcome, r.winner, r.payer),
        (Outcome::RobKan, Some(2), Some(1))
    );
    assert_eq!(r.tai.get(K::RobKan), 1);
    // 門清 1 + 四暗刻 5 + 搶槓 1；兩邊都不是莊家
    assert_eq!(r.payments, [0, -240, 240, 0]);
    assert_eq!(g.melds(1)[0].kind, MeldKind::Pon);
}

#[test]
fn added_kan_completes_when_nobody_robs() {
    let g = run(before_robbing(), &[(2, A::Pass)]);
    assert_eq!(g.melds(1)[0].kind, MeldKind::AddedKan);
    assert_eq!(g.actor(), Some(1));
    assert_eq!(g.hand(1)[t("8m") as usize], 1, "從牌尾補牌");
}

#[test]
fn kan_needs_a_replacement_tile_and_opens_kan_draw_win() {
    // 莊家暗槓 1 筒後從牌尾補進 8 萬自摸
    let g = game(["67m111999p111999s22m", J_A, J_B, J_C], "1p", "8m");
    let g = run(g, &[(0, A::ConcealedKan(t("1p"))), (0, A::Win)]);
    let r = g.result().unwrap();
    assert_eq!(r.outcome, Outcome::SelfDraw);
    assert_eq!(r.tai.get(K::KanDraw), 1);
    assert_eq!(r.tai.get(K::ConcealedSelfDraw), 3);
    assert_eq!(r.tai.get(K::Heaven), 0, "槓過就不是天胡");
}

#[test]
fn heaven_hand() {
    let g = game([READY, J_A, J_B, J_C], "8m", "");
    let g = run(g, &[(0, A::Win)]);
    let r = g.result().unwrap();
    assert_eq!(r.tai.get(K::Heaven), 16);
    // 天胡 16 + 四暗刻 5 + 莊家 1 = 22 台，三家各付
    assert_eq!(r.payments, [1620, -540, -540, -540]);
}

#[test]
fn seven_flowers_rob_the_eighth() {
    let g = game(
        ["1234567f67m111p3777z", "8f47m2468p258s112233z", J_B, J_C],
        "",
        "",
    );
    let r = g.result().expect("七搶一應立即結束");
    assert_eq!(
        (r.outcome, r.winner, r.payer),
        (Outcome::SevenFlowers, Some(0), Some(1))
    );
    assert_eq!(r.payments, [280, -280, 0, 0]); // 8 台 + 莊家 1 台
}

#[test]
fn concealed_kan_is_hidden_from_others() {
    let g = game(
        ["1111m47m2468p258s123z", "2258m1379p147s23377z", J_B, J_C],
        "7z",
        "9s",
    );
    let g = run(g, &[(0, A::ConcealedKan(t("1m")))]);
    assert_eq!(g.observe(0).melds[0][0].tile, t("1m"));
    let seen = g.observe(1).melds[3][0];
    assert_eq!(
        (seen.kind, seen.known_tile()),
        (MeldKind::ConcealedKan, None)
    );
}

#[test]
fn observation_uses_relative_seats() {
    let g = game([JUNK0, JUNK1, JUNK2, "147m258p369s1234567z"], "9m", "");
    let g = run(g, &[(0, A::Discard(t("9m")))]);
    let seen = g.observe(2);
    assert_eq!(seen.dealer, 2);
    assert_eq!(seen.discards[0].seat, 2);
    assert_eq!(seen.seat_wind(), 2);
}

#[test]
fn exhausted_wall_is_a_draw() {
    let mut g = Game::new(
        Rules::default(),
        Setup {
            dealer: 0,
            round_wind: 0,
            streak: 0,
        },
        1,
    );
    while g.result().is_none() {
        let legal = g.legal_actions();
        // 能不要就不要，否則打第一張
        let action = if legal.contains(&A::Pass) {
            A::Pass
        } else {
            *legal.iter().find(|a| matches!(a, A::Discard(_))).unwrap()
        };
        g = g.apply(action).unwrap();
    }
    let r = g.result().unwrap();
    assert_eq!(r.outcome, Outcome::Exhausted);
    assert_eq!(r.payments, [0; 4]);
    assert_eq!(g.draws_left(), 0);
}

#[test]
fn invalid_walls_are_rejected() {
    let mut wall = stacked([JUNK0, JUNK1, JUNK2, "147m258p369s1234567z"], "", "");
    wall[0] = wall[1];
    assert!(Game::from_wall(
        Rules::default(),
        Setup {
            dealer: 0,
            round_wind: 0,
            streak: 0
        },
        wall
    )
    .is_err());
}

#[test]
fn dealer_keeps_seat_on_win_and_draw() {
    let m = Match::new(Rules::default(), 0);
    let m = m.advance([0; 4], None); // 流局
    assert_eq!((m.dealer, m.streak), (0, 1));
    let m = m.advance([300, -100, -100, -100], Some(0)); // 莊家胡
    assert_eq!((m.dealer, m.streak), (0, 2));
    let m = m.advance([-100, 100, 0, 0], Some(1));
    assert_eq!((m.dealer, m.streak, m.round_wind), (1, 0, 0));
    assert_eq!(m.scores, [200, 0, -100, -100]);
}

#[test]
fn match_ends_after_four_rounds() {
    let mut m = Match::new(Rules::default(), 2);
    for hand in 0..16 {
        assert!(!m.finished());
        assert_eq!(m.round_wind, hand / 4);
        m = m.advance([0; 4], Some((m.dealer + 1) % 4));
    }
    assert!(m.finished());
}

#[test]
fn no_kan_right_after_a_claim() {
    // 座位 1 有四張 7 中，碰完 5 萬必須先出牌
    let hands = [
        HAS_5M,
        "55m2468p258s4457777z",
        READY,
        "369m2357p258s223344z",
    ];
    let g = run(
        game(hands, "6z", ""),
        &[(0, A::Discard(t("5m"))), (1, A::Pon), (2, A::Pass)],
    );
    assert_eq!(g.actor(), Some(1));
    assert_eq!(g.hand(1)[t("7z") as usize], 4);
    let legal = g.legal_actions();
    assert!(legal.iter().all(|a| matches!(a, A::Discard(_))));
}

#[test]
fn winning_on_the_last_tile_scores_last_draw() {
    // 把 8 萬換到最後一張可摸的位置，由座位 3 摸到；其餘時候摸什麼打什麼
    let mut wall = stacked([JUNK0, J_A, J_B, READY], "", "");
    let last = 144 - 16 - 1;
    let found = (64..144).find(|&i| wall[i] == t("8m")).unwrap();
    wall.swap(last, found);
    let setup = Setup {
        dealer: 0,
        round_wind: 0,
        streak: 0,
    };
    let mut g = Game::from_wall(Rules::default(), setup, wall).unwrap();
    while g.draws_left() > 0 {
        let seat = g.actor().unwrap();
        let action = match g.observe(seat).drawn {
            Some(tile) => A::Discard(tile),
            None => A::Pass,
        };
        g = g.apply(action).unwrap();
    }
    let g = run(g, &[(3, A::Win)]);
    assert_eq!(g.result().unwrap().tai.get(K::LastDraw), 1);
}

#[test]
fn match_aborts_when_the_streak_exceeds_twenty() {
    let mut m = Match::new(Rules::default(), 0);
    for _ in 0..20 {
        m = m.advance([0; 4], None);
    }
    assert_eq!(m.streak, 20);
    assert!(!m.finished(), "連 20 仍要打");
    let m = m.advance([0; 4], None);
    assert!(m.aborted() && m.finished());
}
