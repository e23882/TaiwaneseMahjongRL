//! 檢查引擎用的工具。
//!   selfplay stats [局數] [random|greedy]  單執行緒對打，列出速度與台數分布
//!   selfplay dump [手數]                    輸出隨機手牌的分析，供 tools/crosscheck.py 比對
use mahjong_engine::bots::{greedy, random};
use mahjong_engine::game::Outcome;
use mahjong_engine::hand::{shanten, waits};
use mahjong_engine::match_state::Match;
use mahjong_engine::rules::{Rules, TaiKind};
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let count = |default: u64| match args.get(1) {
        Some(text) => text
            .parse()
            .map_err(|_| format!("數量必須是正整數：{text}")),
        None => Ok(default),
    };
    match args.first().map(String::as_str) {
        Some("stats") => stats(count(10_000)?, args.get(2).map_or("greedy", String::as_str)),
        Some("dump") => {
            dump(count(10_000)?);
            Ok(())
        }
        _ => Err("用法：selfplay stats [局數] [random|greedy] 或 selfplay dump [手數]".into()),
    }
}

fn stats(hands: u64, bot: &str) -> Result<(), String> {
    let play = match bot {
        "greedy" => greedy,
        "random" => random,
        _ => return Err(format!("不認得的玩家：{bot}")),
    };
    let mut rng = fastrand::Rng::with_seed(0);
    shanten(&[0; 34], 0); // 先建立查表，不計入時間
    let start = Instant::now();
    let (mut steps, mut tai_total, mut wins, mut longest) = (0u64, 0i64, 0u64, 0u32);
    let mut outcomes = [0u64; 5];
    let mut kinds = [0u64; TaiKind::COUNT];
    let (mut matches, mut aborted) = (0u64, 0u64);
    let mut table = Match::new(Rules::default(), 0);
    for seed in 0..hands {
        let mut game = table.deal(seed);
        while game.result().is_none() {
            game = game.apply(play(&game, &mut rng))?;
            steps += 1;
        }
        let result = game.result().expect("已結束");
        outcomes[result.outcome as usize] += 1;
        if result.winner.is_some() {
            wins += 1;
            tai_total += result.tai.total() as i64;
        }
        for (kind, _) in result.tai.entries() {
            kinds[kind as usize] += 1;
        }
        table = table.advance(result.payments, result.winner.map(|w| w as u8));
        longest = longest.max(table.streak);
        if table.finished() {
            matches += 1;
            aborted += table.aborted() as u64;
            table = Match::new(Rules::default(), 0);
        }
    }
    let seconds = start.elapsed().as_secs_f64();
    println!(
        "{hands} 局 {seconds:.2} 秒：每秒 {:.0} 局、{:.0} 次決策",
        hands as f64 / seconds,
        steps as f64 / seconds
    );
    let names = [
        (Outcome::SelfDraw, "自摸"),
        (Outcome::Discard, "放銃"),
        (Outcome::RobKan, "搶槓"),
        (Outcome::SevenFlowers, "七搶一"),
        (Outcome::Exhausted, "流局"),
    ];
    for (outcome, name) in names {
        println!(
            "{name} {:.2}%",
            outcomes[outcome as usize] as f64 * 100.0 / hands as f64
        );
    }
    println!(
        "胡牌平均 {:.2} 台（不含莊家台），最長連莊 {longest}",
        tai_total as f64 / wins.max(1) as f64
    );
    println!("結束 {matches} 將，其中 {aborted} 將因連莊過多中止");
    for kind in TaiKind::ALL {
        println!(
            "  {} {:.3}%",
            kind.label(),
            kinds[kind as usize] as f64 * 100.0 / wins.max(1) as f64
        );
    }
    Ok(())
}

/// 每行：各牌種張數、副露組數、向聽數、聽牌遮罩。花色偏少的手牌較容易成形。
fn dump(hands: u64) {
    let mut rng = fastrand::Rng::with_seed(1);
    for _ in 0..hands {
        let melds = rng.usize(0..=5);
        let size = (5 - melds) * 3 + 1;
        let kinds = [34, 18, 9, 9][rng.usize(0..4)];
        let offset = rng.usize(0..=34 - kinds);
        let mut pool: Vec<usize> = (0..kinds * 4).map(|i| offset + i / 4).collect();
        rng.shuffle(&mut pool);
        let mut counts = [0u8; 34];
        pool[..size].iter().for_each(|&t| counts[t] += 1);
        let digits: String = counts.iter().map(u8::to_string).collect();
        println!(
            "{digits} {melds} {} {}",
            shanten(&counts, melds),
            waits(&counts, melds)
        );
    }
}
