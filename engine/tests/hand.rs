//! 向聽數、胡牌與聽牌。
use mahjong_engine::hand::{is_win, shanten, waits};
use mahjong_engine::tiles::{parse_counts, parse_tiles};

fn wait_list(text: &str, melds: usize) -> Vec<u8> {
    let mask = waits(&parse_counts(text).unwrap(), melds);
    (0..34).filter(|t| mask >> t & 1 == 1).collect()
}

#[test]
fn complete_hands_win() {
    assert!(is_win(&parse_counts("123456789m123p11155s").unwrap(), 0));
    assert!(is_win(&parse_counts("55z").unwrap(), 5));
    assert!(is_win(&parse_counts("11122233344455m123p").unwrap(), 0));
    assert!(!is_win(&parse_counts("123456789m123p11255s").unwrap(), 0));
}

#[test]
fn special_shapes_do_not_win() {
    // 八對半（嚦咕嚦咕）沒有列入規則
    assert!(!is_win(&parse_counts("1133557799m113355p7z").unwrap(), 0));
}

#[test]
fn shanten_counts_missing_tiles() {
    assert_eq!(shanten(&parse_counts("123456789m123p1155s").unwrap(), 0), 0);
    assert_eq!(
        shanten(&parse_counts("123456789m12p1155s1z").unwrap(), 0),
        1
    );
    assert_eq!(shanten(&parse_counts("5z").unwrap(), 5), 0);
}

#[test]
fn waits_list_every_winning_tile() {
    assert_eq!(
        wait_list("123456789m123p1155s", 0),
        parse_tiles("15s").unwrap()
    );
    assert_eq!(wait_list("1234s", 4), parse_tiles("14s").unwrap());
    assert_eq!(wait_list("5z", 5), parse_tiles("5z").unwrap());
    assert_eq!(wait_list("13s9p9p", 4), parse_tiles("2s").unwrap());
    assert!(wait_list("13s9p1z", 4).is_empty());
}

#[test]
fn cannot_wait_on_a_fifth_copy() {
    // 單吊第五張不存在
    assert!(wait_list("1111z", 4).is_empty());
}

#[test]
fn parser_rejects_bad_input() {
    for bad in ["12", "8z", "11111m", "1x", "m"] {
        assert!(parse_counts(bad).is_err(), "{bad} 應該被拒絕");
    }
}
