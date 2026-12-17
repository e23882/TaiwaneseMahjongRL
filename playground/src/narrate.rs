//! 把前後兩個狀態的差異寫成過程紀錄。`viewer` 有值時，只寫該座位看得到的內容。
use mahjong_engine::claims::Action;
use mahjong_engine::game::{Game, Outcome, Phase};
use mahjong_engine::meld::{Meld, MeldKind};
use mahjong_engine::tiles::{name, Tile, FLOWER_BASE};

pub const PLAYERS: [&str; 4] = ["甲", "乙", "丙", "丁"];

pub fn opening(game: &Game, viewer: Option<usize>) -> Vec<String> {
    let dealer = game.setup().dealer as usize;
    let mut lines = vec![format!("開局，{}做莊", PLAYERS[dealer])];
    for (seat, player) in PLAYERS.iter().enumerate() {
        if game.flowers(seat) != 0 {
            lines.push(format!("{player}補花 {}", flowers(game.flowers(seat))));
        }
    }
    lines.extend(drawn(game, viewer));
    lines.extend(ending(game));
    lines
}

/// 沒有可見變化時為空，例如有人放棄吃碰。
pub fn step(before: &Game, action: Action, after: &Game, viewer: Option<usize>) -> Vec<String> {
    let mut lines = Vec::new();
    let actor = before.actor().expect("有動作就有人行動");
    match action {
        Action::Discard(tile) => lines.push(format!("{}打 {}", PLAYERS[actor], name(tile))),
        Action::AddedKan(tile) => lines.push(format!("{}加槓 {}", PLAYERS[actor], name(tile))),
        _ => {}
    }
    let offered = match *before.phase() {
        Phase::Claim { tile, .. } => Some(tile),
        _ => None,
    };
    for (seat, player) in PLAYERS.iter().enumerate() {
        for meld in &after.melds(seat)[before.melds(seat).len()..] {
            let hidden = meld.is_concealed() && viewer.is_some_and(|v| v != seat);
            let text = if hidden {
                "暗槓".into()
            } else {
                describe(meld, offered)
            };
            lines.push(format!("{player}{text}"));
        }
        let gained = after.flowers(seat) & !before.flowers(seat);
        if gained != 0 {
            lines.push(format!("{player}補花 {}", flowers(gained)));
        }
    }
    if after.draws_left() < before.draws_left() {
        lines.extend(drawn(after, viewer));
    }
    lines.extend(ending(after));
    lines
}

fn describe(meld: &Meld, offered: Option<Tile>) -> String {
    match (meld.kind, offered) {
        (MeldKind::Chi, Some(taken)) => {
            let own: Vec<String> = meld.tiles().filter(|&t| t != taken).map(name).collect();
            format!("用 {} 吃 {}", own.join(" "), name(taken))
        }
        (MeldKind::Chi, None) => unreachable!("吃一定是回應別家打的牌"),
        (MeldKind::Pon, _) => format!("碰 {}", name(meld.tile)),
        (MeldKind::ConcealedKan, _) => format!("暗槓 {}", name(meld.tile)),
        (MeldKind::OpenKan | MeldKind::AddedKan, _) => format!("槓 {}", name(meld.tile)),
    }
}

fn drawn(game: &Game, viewer: Option<usize>) -> Option<String> {
    match *game.phase() {
        Phase::Turn {
            seat,
            drawn: Some(_),
            ..
        } if viewer.is_some_and(|v| v != seat as usize) => {
            Some(format!("{}摸牌", PLAYERS[seat as usize]))
        }
        Phase::Turn {
            seat,
            drawn: Some(tile),
            ..
        } => Some(format!("{}摸 {}", PLAYERS[seat as usize], name(tile))),
        _ => None,
    }
}

fn ending(game: &Game) -> Option<String> {
    let result = game.result()?;
    let player = |seat: Option<usize>| PLAYERS[seat.expect("胡牌必有此座位")];
    let tile = || name(result.tile.expect("胡牌必有胡的牌"));
    Some(match result.outcome {
        Outcome::SelfDraw => format!("{}自摸 {}", player(result.winner), tile()),
        Outcome::Discard => format!(
            "{}胡 {}，{}放銃",
            player(result.winner),
            tile(),
            player(result.payer)
        ),
        Outcome::RobKan => format!(
            "{}搶{}的槓，胡 {}",
            player(result.winner),
            player(result.payer),
            tile()
        ),
        Outcome::SevenFlowers => format!(
            "{}七張花搶{}的一張花",
            player(result.winner),
            player(result.payer)
        ),
        Outcome::Exhausted => "牌摸完了，流局".into(),
    })
}

fn flowers(mask: u8) -> String {
    let held = (0..8).filter(|i| mask >> i & 1 == 1);
    held.map(|i| name(FLOWER_BASE + i))
        .collect::<Vec<_>>()
        .join(" ")
}
