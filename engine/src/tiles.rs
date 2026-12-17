//! 牌的編碼：0–8 萬(m)、9–17 筒(p)、18–26 索(s)、27–33 東南西北中發白(1z–7z)、
//! 34–41 春夏秋冬梅蘭竹菊(1f–8f)。

pub type Tile = u8;
/// 各牌種的張數，不含花牌。
pub type Counts = [u8; KINDS];

pub const KINDS: usize = 34;
pub const COPIES: u8 = 4;
pub const FLOWER_BASE: Tile = 34;
pub const FLOWERS: usize = 8;
pub const TILE_TOTAL: usize = 144;
pub const HAND_SIZE: usize = 16;
pub const MELDS_TO_WIN: usize = 5;
pub const EAST: Tile = 27;
pub const RED: Tile = 31;

const HONOR_NAMES: [&str; 15] = [
    "東", "南", "西", "北", "中", "發", "白", "春", "夏", "秋", "冬", "梅", "蘭", "竹", "菊",
];

pub fn is_honor(tile: Tile) -> bool {
    (EAST..FLOWER_BASE).contains(&tile)
}

pub fn is_flower(tile: Tile) -> bool {
    tile >= FLOWER_BASE
}

/// 點數 0–8，只適用於萬筒索。
pub fn rank(tile: Tile) -> u8 {
    debug_assert!(tile < EAST);
    tile % 9
}

pub fn name(tile: Tile) -> String {
    match tile {
        0..=26 => format!("{}{}", tile % 9 + 1, ["萬", "筒", "索"][tile as usize / 9]),
        27..=41 => HONOR_NAMES[tile as usize - 27].to_string(),
        _ => format!("?{tile}"),
    }
}

/// 解析 `123m45p1z2f`，保留順序。
pub fn parse_tiles(text: &str) -> Result<Vec<Tile>, String> {
    let mut tiles = Vec::new();
    let mut digits: Vec<u8> = Vec::new();
    for c in text.chars().filter(|c| !c.is_whitespace()) {
        if let Some(digit @ 1..=9) = c.to_digit(10) {
            digits.push(digit as u8 - 1);
            continue;
        }
        let (base, size) = match c {
            'm' => (0, 9),
            'p' => (9, 9),
            's' => (18, 9),
            'z' => (EAST, 7),
            'f' => (FLOWER_BASE, 8),
            _ => return Err(format!("無法解析 {text:?} 中的 {c:?}")),
        };
        if digits.is_empty() || digits.iter().any(|&d| d >= size) {
            return Err(format!("{text:?} 中 {c:?} 前的數字不正確"));
        }
        tiles.extend(digits.drain(..).map(|d| base + d));
    }
    if digits.is_empty() {
        Ok(tiles)
    } else {
        Err(format!("{text:?} 結尾缺少花色"))
    }
}

/// 解析手牌成各牌種張數，不接受花牌。
pub fn parse_counts(text: &str) -> Result<Counts, String> {
    let mut counts = [0; KINDS];
    for tile in parse_tiles(text)? {
        if is_flower(tile) {
            return Err("手牌不能有花牌".into());
        }
        counts[tile as usize] += 1;
        if counts[tile as usize] > COPIES {
            return Err(format!("{} 超過 {COPIES} 張", name(tile)));
        }
    }
    Ok(counts)
}
