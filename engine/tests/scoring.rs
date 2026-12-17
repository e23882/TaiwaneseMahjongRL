//! 台數與付點。座位風：0 東（莊家）、1 南、2 西、3 北。
use mahjong_engine::meld::{Meld, MeldKind};
use mahjong_engine::rules::{Rules, TaiKind as K};
use mahjong_engine::scoring::{payments, score, TaiSheet, WinContext, WinSource};
use mahjong_engine::tiles::{parse_counts, parse_tiles};

fn meld(kind: MeldKind, tile: &str) -> Meld {
    Meld {
        kind,
        tile: parse_tiles(tile).unwrap()[0],
    }
}
fn chi(t: &str) -> Meld {
    meld(MeldKind::Chi, t)
}
fn pon(t: &str) -> Meld {
    meld(MeldKind::Pon, t)
}
fn ankan(t: &str) -> Meld {
    meld(MeldKind::ConcealedKan, t)
}

fn context<'a>(hand: &str, melds: &'a [Meld], win: &str, source: WinSource) -> WinContext<'a> {
    WinContext {
        hand: parse_counts(hand).unwrap(),
        melds,
        flowers: 0,
        win_tile: parse_tiles(win).unwrap()[0],
        source,
        last_tile: false,
        first_turn: false,
        seat_wind: 1,
        round_wind: 0,
    }
}
fn sheet(ctx: WinContext) -> TaiSheet {
    score(&ctx, &Rules::default()).expect("應該是胡牌")
}
fn ron(hand: &str, melds: &[Meld], win: &str) -> TaiSheet {
    sheet(context(hand, melds, win, WinSource::Discard))
}
fn tsumo(hand: &str, melds: &[Meld], win: &str) -> TaiSheet {
    sheet(context(hand, melds, win, WinSource::SelfDraw))
}

/// 比對完整的台數明細，多算或少算都會失敗。
fn expect(actual: TaiSheet, wanted: &[(K, u8)]) {
    let mut got: Vec<_> = actual.entries().collect();
    let mut want = wanted.to_vec();
    got.sort();
    want.sort();
    assert_eq!(got, want);
}

const OPEN_WAIT: &str = "123456789m123456p55s"; // 進 6p 為雙面聽

#[test]
fn concealed_and_self_draw() {
    expect(ron(OPEN_WAIT, &[], "6p"), &[(K::Concealed, 1)]);
    expect(tsumo(OPEN_WAIT, &[], "6p"), &[(K::ConcealedSelfDraw, 3)]);
    let melds = [chi("1m")];
    expect(
        tsumo("456789m123456p55s", &melds, "6p"),
        &[(K::SelfDraw, 1)],
    );
    expect(ron("456789m123456p55s", &melds, "6p"), &[]); // 平胡不計台，但仍可胡
}

#[test]
fn concealed_kan_keeps_the_hand_concealed() {
    let melds = [ankan("9s")];
    expect(ron("456789m123456p55s", &melds, "6p"), &[(K::Concealed, 1)]);
}

#[test]
fn single_wait_needs_exactly_one_kind() {
    expect(
        ron("123456789m123p789p55s", &[], "5s"),
        &[(K::Concealed, 1), (K::SingleWait, 1)],
    );
    expect(
        ron(
            "123m55s",
            &[chi("1p"), chi("4p"), chi("7p"), chi("1s")],
            "3m",
        ),
        &[(K::SingleWait, 1)],
    ); // 邊張
    expect(
        ron(
            "234m55s",
            &[chi("1p"), chi("4p"), chi("7p"), chi("1s")],
            "3m",
        ),
        &[(K::SingleWait, 1)],
    ); // 中洞
    expect(
        ron(
            "12344s",
            &[chi("1p"), chi("4p"), chi("7p"), chi("1m")],
            "4s",
        ),
        &[],
    ); // 1、4 索兩面單吊
}

#[test]
fn winds_dragons_and_flowers() {
    let melds = [pon("1z"), pon("2z"), pon("5z")];
    let mut ctx = context("123456m99s", &melds, "6m", WinSource::Discard);
    expect(
        sheet(ctx),
        &[(K::RoundWind, 1), (K::SeatWind, 1), (K::Dragon, 1)],
    );
    ctx.flowers = 0b0010_0011; // 春、夏、蘭；南家的正花是夏和蘭
    assert_eq!(sheet(ctx).get(K::Flower), 2);
    ctx.seat_wind = 0; // 東風圈東家：同一組刻子計圈風與門風
    assert_eq!(
        sheet(ctx).get(K::RoundWind) + sheet(ctx).get(K::SeatWind),
        2
    );
}

#[test]
fn dragon_and_wind_families_do_not_stack() {
    let small = [pon("5z"), pon("6z"), chi("1m"), chi("1p")];
    expect(ron("234s77z", &small, "4s"), &[(K::SmallDragons, 4)]);
    let big = [pon("5z"), pon("6z"), pon("7z"), chi("1m")];
    expect(ron("234s99p", &big, "4s"), &[(K::BigDragons, 8)]);
    let small = [pon("1z"), pon("2z"), pon("3z"), chi("1m")];
    expect(ron("234s44z", &small, "4s"), &[(K::SmallWinds, 8)]);
    let big = [pon("1z"), pon("2z"), pon("3z"), pon("4z")];
    expect(ron("234s99p", &big, "4s"), &[(K::BigWinds, 16)]);
}

#[test]
fn ron_on_a_pair_does_not_make_a_concealed_triplet() {
    let hand = "111555m999p123s44s777p";
    expect(
        ron(hand, &[], "1m"),
        &[(K::Concealed, 1), (K::ThreeConcealed, 2)],
    );
    expect(
        tsumo(hand, &[], "1m"),
        &[(K::ConcealedSelfDraw, 3), (K::FourConcealed, 5)],
    );
}

#[test]
fn ron_tile_is_credited_to_a_run_when_possible() {
    // 1m 可以算在 123m，111m 仍是暗刻
    let hand = "1111m23m555p777s999s22z";
    let actual = ron(hand, &[], "1m");
    assert_eq!(actual.get(K::FourConcealed), 5);
}

#[test]
fn triplets_and_flushes() {
    let melds = [pon("1m"), pon("9p"), pon("5s")];
    expect(ron("333p777s44z", &melds, "3p"), &[(K::AllTriplets, 4)]);
    let melds = [chi("1m"), pon("4z")];
    expect(ron("345567789m22m", &melds, "5m"), &[(K::HalfFlush, 4)]);
    let melds = [chi("1m"), pon("9m")];
    expect(ron("345567678m22m", &melds, "5m"), &[(K::FullFlush, 8)]);
}

#[test]
fn all_honors_scores_only_its_parts() {
    let melds = [pon("1z"), pon("3z"), pon("4z"), pon("5z")];
    // 東風圈南家：字一色本身不計台，只計圈風、小三元、碰碰胡
    expect(
        ron("66677z", &melds, "6z"),
        &[(K::RoundWind, 1), (K::SmallDragons, 4), (K::AllTriplets, 4)],
    );
}

#[test]
fn all_melded_replaces_single_wait() {
    let melds = [chi("1m"), chi("4m"), chi("1p"), chi("4p"), chi("7s")];
    expect(ron("55s", &melds, "5s"), &[(K::AllMelded, 2)]);
    // 自摸是半求，不計台，只剩自摸與獨聽
    expect(
        tsumo("55s", &melds, "5s"),
        &[(K::SelfDraw, 1), (K::SingleWait, 1)],
    );
}

#[test]
fn win_circumstances() {
    let melds = [chi("1m")];
    let hand = "456789m123456p55s";
    expect(
        sheet(context(hand, &melds, "6p", WinSource::RobKan)),
        &[(K::RobKan, 1)],
    );
    let mut ctx = context(hand, &melds, "6p", WinSource::KanDraw);
    ctx.last_tile = true;
    expect(
        sheet(ctx),
        &[(K::SelfDraw, 1), (K::KanDraw, 1), (K::LastDraw, 1)],
    );
    let mut ctx = context(hand, &melds, "6p", WinSource::Discard);
    ctx.last_tile = true; // 河底撈魚不計台
    expect(sheet(ctx), &[]);
}

#[test]
fn heaven_and_earth() {
    let mut ctx = context(OPEN_WAIT, &[], "6p", WinSource::SelfDraw);
    ctx.first_turn = true;
    expect(sheet(ctx), &[(K::Earth, 16)]);
    ctx.seat_wind = 0;
    expect(sheet(ctx), &[(K::Heaven, 16)]);
}

#[test]
fn non_winning_hand_has_no_score() {
    let ctx = context("123456789m123457p5s5z", &[], "7p", WinSource::Discard);
    assert!(score(&ctx, &Rules::default()).is_none());
}

#[test]
fn payment_rules() {
    let r = Rules::default();
    // 閒家胡閒家：底 + 3 台
    assert_eq!(payments(&r, 1, Some(2), 0, 2, 3), [0, 160, -160, 0]);
    // 閒家胡莊家，連 2：另加 1 + 2×2 = 5 台
    assert_eq!(payments(&r, 1, Some(0), 0, 2, 3), [-260, 260, 0, 0]);
    // 莊家胡閒家
    assert_eq!(payments(&r, 0, Some(3), 0, 1, 0), [160, 0, 0, -160]);
    // 閒家自摸：只有莊家多付
    assert_eq!(payments(&r, 1, None, 0, 0, 1), [-140, 380, -120, -120]);
    // 莊家自摸：三家都多付
    assert_eq!(payments(&r, 2, None, 2, 1, 1), [-180, -180, 540, -180]);
}

#[test]
fn rules_file_is_validated() {
    let text = include_str!("../rules.toml");
    assert_eq!(Rules::parse(text).unwrap(), Rules::default());
    assert!(Rules::parse(&text.replace("half_flush", "half_flash")).is_err());
    assert!(Rules::parse(&text.replace("base = 100", "base = 0")).is_err());
}
