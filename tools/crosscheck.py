"""拿既有的 Python 引擎（TaiwanMahjongAI）核對 Rust 引擎的向聽數與聽牌。

用法：selfplay dump 50000 > hands.txt
     python tools/crosscheck.py hands.txt <TaiwanMahjongAI 的路徑>
"""

import sys
from collections import Counter
from pathlib import Path


def main() -> int:
    if len(sys.argv) != 3:
        print(__doc__)
        return 2
    sys.path.insert(0, str(Path(sys.argv[2]) / "src"))
    from taiwan_mahjong.hand import shanten, winning_tiles

    levels: Counter = Counter()
    mismatches = 0
    for line in Path(sys.argv[1]).read_text().splitlines():
        digits, melds, level, mask = line.split()
        counts = tuple(map(int, digits))
        expected_level = shanten(counts, int(melds))
        expected = winning_tiles(counts, int(melds))
        # 舊引擎會列出手上已有四張的牌，實際上不可能再摸到
        expected_mask = sum(1 << tile for tile in expected if counts[tile] < 4)
        levels[int(level)] += 1
        if (int(level), int(mask)) != (expected_level, expected_mask):
            mismatches += 1
            if mismatches <= 10:
                print("不一致", line, expected_level, sorted(expected))
    print(f"比對 {sum(levels.values())} 手，不一致 {mismatches}；向聽分布 {dict(sorted(levels.items()))}")
    return 1 if mismatches else 0


if __name__ == "__main__":
    sys.exit(main())
