use mahjong_engine::game::{Action, Game, Setup};
use mahjong_engine::rules::Rules;
use mahjong_engine::tiles::{parse_tiles, Tile, TILE_TOTAL};

pub fn t(text: &str) -> Tile {
    parse_tiles(text).unwrap()[0]
}

/// 排好牌牆：四家起手（從莊家起）、依序摸的牌、從牌尾補的牌。其餘自動填滿。
pub fn stacked(hands: [&str; 4], draws: &str, tail: &str) -> [Tile; TILE_TOTAL] {
    let mut left: Vec<Tile> = (0..34).flat_map(|k| [k; 4]).chain(34..42).collect();
    let mut take = |text: &str| -> Vec<Tile> {
        let tiles = parse_tiles(text).unwrap();
        for tile in &tiles {
            let at = left
                .iter()
                .position(|x| x == tile)
                .expect("同一張牌用了太多次");
            left.remove(at);
        }
        tiles
    };
    let mut front: Vec<Tile> = Vec::new();
    for hand in hands {
        let tiles = take(hand);
        assert_eq!(tiles.len(), 16, "起手應為 16 張：{hand}");
        front.extend(tiles);
    }
    front.extend(take(draws));
    let mut back = take(tail);
    back.reverse(); // 第一張補牌在最尾端
                    // 剩下的花牌放在保留區，不會被摸到
    left.sort_by_key(|&tile| tile >= 34);
    front.extend(left);
    front.extend(back);
    front.try_into().unwrap()
}

pub fn game(hands: [&str; 4], draws: &str, tail: &str) -> Game {
    let setup = Setup {
        dealer: 0,
        round_wind: 0,
        streak: 0,
    };
    Game::from_wall(Rules::default(), setup, stacked(hands, draws, tail)).unwrap()
}

/// 依序執行動作，每一步都檢查輪到的座位。
pub fn run(mut g: Game, steps: &[(usize, Action)]) -> Game {
    for (i, &(seat, action)) in steps.iter().enumerate() {
        assert_eq!(
            g.actor(),
            Some(seat),
            "第 {i} 步輪到的座位不對（{action:?}）"
        );
        g = g
            .apply(action)
            .unwrap_or_else(|e| panic!("第 {i} 步 {action:?}：{e}"));
    }
    g
}
