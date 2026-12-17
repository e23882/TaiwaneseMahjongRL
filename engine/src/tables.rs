//! 單一花色的「距離表」：湊成 m 組面子（加或不加一對眼）還缺幾張。
use std::sync::OnceLock;

/// 索引為 `組數 * 2 + 是否有眼`。
pub type Costs = [u8; 12];
const FAR: u8 = 20;
const MAX_MELDS: usize = 5;

pub struct Tables {
    suit: Vec<Costs>,
    honor: Vec<Costs>,
}

impl Tables {
    pub fn suit(&self, counts: &[u8]) -> &Costs {
        &self.suit[index(counts)]
    }
    pub fn honor(&self, counts: &[u8]) -> &Costs {
        &self.honor[index(counts)]
    }
}

pub fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(|| Tables {
        suit: build(9, true),
        honor: build(7, false),
    })
}

fn index(counts: &[u8]) -> usize {
    counts.iter().rev().fold(0, |acc, &c| acc * 5 + c as usize)
}

fn build(kinds: usize, runs: bool) -> Vec<Costs> {
    let size = 5usize.pow(kinds as u32);
    let mut table = vec![[FAR; 12]; size];
    let mut shapes: Vec<Vec<usize>> = (0..kinds).map(|k| vec![k; 3]).collect();
    if runs {
        shapes.extend((0..kinds - 2).map(|k| vec![k, k + 1, k + 2]));
    }
    mark(&mut table, &shapes, &mut vec![0; kinds], 0, 0);

    let steps: Vec<usize> = (0..kinds).map(|k| 5usize.pow(k as u32)).collect();
    // 多出來的牌不影響完成度
    for at in 0..size {
        for &step in &steps {
            if at / step % 5 > 0 {
                let less = table[at - step];
                for (cost, other) in table[at].iter_mut().zip(less) {
                    if other == 0 {
                        *cost = 0;
                    }
                }
            }
        }
    }
    // 少一張就多一步；同種牌最多四張的限制由索引範圍保證
    for at in (0..size).rev() {
        for &step in &steps {
            if at / step % 5 < 4 {
                let more = table[at + step];
                for (cost, other) in table[at].iter_mut().zip(more) {
                    *cost = (*cost).min(other + 1).min(FAR);
                }
            }
        }
    }
    table
}

/// 標出所有剛好由面子與眼組成的牌形。
fn mark(
    table: &mut [Costs],
    shapes: &[Vec<usize>],
    counts: &mut Vec<u8>,
    from: usize,
    melds: usize,
) {
    table[index(counts)][melds * 2] = 0;
    for pair in 0..counts.len() {
        if counts[pair] <= 2 {
            counts[pair] += 2;
            table[index(counts)][melds * 2 + 1] = 0;
            counts[pair] -= 2;
        }
    }
    if melds == MAX_MELDS {
        return;
    }
    for (i, shape) in shapes.iter().enumerate().skip(from) {
        for &k in shape {
            counts[k] += 1;
        }
        if counts.iter().all(|&c| c <= 4) {
            mark(table, shapes, counts, i, melds + 1);
        }
        for &k in shape {
            counts[k] -= 1;
        }
    }
}
