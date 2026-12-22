"""從行為反推 AI 學到了什麼：讓 AI 坐一家、三家 efficiency 考官，記下 AI 的每個決定；
再讓 efficiency 自己坐同一家當對照組。判斷危險牌時用 oracle（別家真正在聽的牌），
這份資訊只給分析用，AI 出牌時看不到。

用法（在 trainer 目錄）：
  .venv\\Scripts\\python.exe -X utf8 ..\\tools\\analyze_ai.py --deals 2000 --baseline 1000
"""

from __future__ import annotations

import argparse
import json
import sys
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

TRAINER = Path(__file__).resolve().parents[1] / "trainer"
sys.path.insert(0, str(TRAINER))

import mahjong_env as env  # noqa: E402
import torch  # noqa: E402

from mahjong_rl import config as configuration  # noqa: E402
from mahjong_rl import examiners, limits, storage  # noqa: E402
from mahjong_rl.compute import Compute  # noqa: E402
from mahjong_rl.model import Actor  # noqa: E402
from mahjong_rl.rollout import Hand, chooser  # noqa: E402

SEATS, KINDS = 4, 34
KAN, CHI, PON, OPEN_KAN, WIN, PASS = 34, 68, 71, 72, 73, 74
EAST, RED = 27, 31
FIRST_SEED = 3_000_000_000
CHUNK = 25
SEAT_BASE = 16  # 每家 6 個平面，自己是 0，之後是下家、對家、上家
FIELDS = (
    "claim", "action", "shanten", "draws_left", "dealer", "streak",
    "melds_self", "melds_max_other", "can_win", "win_tai",
    "threats", "danger_chosen", "danger_options", "efficient", "ukeire", "ukeire_best",
    "efficient_safe_exists", "category", "own_discards", "offered", "claim_progress",
    "claim_kind_legal", "value_tile", "kan_legal", "next_tenpai_cut",
)


def category(tile: int) -> int:
    """0 中張（3–7）、1 邊張（1、2、8、9）、2 風牌、3 三元牌。"""
    if tile >= RED:
        return 3
    if tile >= EAST:
        return 2
    rank = tile % 9
    return 0 if 2 <= rank <= 6 else 1


def describe_rows(planes, scalars, mask, oracle_planes, actions) -> list[tuple]:
    rows = []
    for p, s, m, o, a in zip(planes, scalars, mask, oracle_planes, actions):
        claim = bool(s[24])
        waits = np.zeros(KINDS, bool)
        threats = 0
        for other in range(3):
            w = o[other * 6 + 4] > 0
            if w.any():
                threats += 1
                passed = p[SEAT_BASE + (other + 1) * 6 + 5] > 0
                waits |= w & ~passed
        legal_discards = np.flatnonzero(m[:KINDS])
        efficient = p[12] > 0
        ukeire = p[13].astype(int)
        tile = int(a) if a < KINDS else -1
        offered = int(np.argmax(p[5])) if p[5].any() else -1
        own_wind = int(np.argmax(p[7]))
        round_wind = int(np.argmax(p[6]))
        value = offered >= RED or offered in (own_wind, round_wind)
        best = ukeire[legal_discards][efficient[legal_discards]].max() if efficient[legal_discards].any() else 0
        progress = 0.0
        if claim and CHI <= a <= OPEN_KAN:
            progress = float(s[28 + int(a) - CHI])
        rows.append((
            claim, int(a), round(float(s[0]) * 8), round(float(s[1]) * 64),
            bool(p[7, EAST]), round(float(s[2]) * 20),
            round(float(s[11]) * 5), round(float(max(s[12:15])) * 5),
            bool(s[26]), round(float(s[27]) * 20),
            threats, bool(tile >= 0 and waits[tile]), int(waits[legal_discards].sum()),
            bool(tile >= 0 and efficient[tile]), int(ukeire[tile]) if tile >= 0 else 0, int(best),
            bool((efficient & ~waits)[legal_discards].any()),
            category(tile) if tile >= 0 else -1,
            int(p[SEAT_BASE + 2].sum() // 25), offered, progress,
            int(m[CHI:CHI + 3].any()) + 2 * int(m[PON]) + 4 * int(m[OPEN_KAN]),
            bool(value), bool(m[KAN:CHI].any()),
            bool(tile >= 0 and efficient[tile] and round(float(s[0]) * 8) == 0),
        ))
    return rows


def play_chunk(model: str | None, project: str, seed: int, deals: int) -> tuple[list, list]:
    torch.set_num_threads(1)
    examiner = examiners.load("efficiency", project)
    choose = None
    if model:
        saved = storage.load(Path(model), torch.device("cpu"))
        actor = Actor(**saved["model"])
        actor.load_state_dict(saved["actor"])
        choose = chooser(actor.eval(), Compute(torch.device("cpu")), greedy=True)
    tables = env.Tables([seed + d for d in range(deals) for _ in range(SEATS)], True, 1)
    decisions, hands = [], []
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(True)
        mine = seats == index % SEATS
        actions = np.empty(len(index), np.int64)
        if choose is not None and mine.any():
            actions[mine] = choose({k: observed[k][mine] for k in ("planes", "scalars", "mask")})[0]
        others = np.flatnonzero(~mine) if choose is not None else np.arange(len(index))
        if len(others):
            actions[others] = examiner(tables, others, observed["mask"][others])
        if mine.any():
            decisions += describe_rows(
                observed["planes"][mine], observed["scalars"][mine], observed["mask"][mine],
                observed["oracle_planes"][mine], actions[mine],
            )
        for hand in (Hand(*row) for row in tables.step(actions)):
            seat = hand.table % SEATS
            hands.append((
                hand.payments[seat], hand.winner == seat, hand.payer == seat,
                hand.outcome, hand.tai if hand.winner == seat else 0, hand.dealer == seat,
                hand.winner >= 0 and hand.winner != seat and hand.payer < 0,
            ))
    return decisions, hands


def collect(pool, model, project, deals) -> tuple[dict, np.ndarray]:
    jobs = [pool.submit(play_chunk, model, project, FIRST_SEED + s, min(CHUNK, deals - s))
            for s in range(0, deals, CHUNK)]
    decisions, hands = [], []
    for job in jobs:
        d, h = job.result()
        decisions += d
        hands += h
    table = {name: np.array([row[i] for row in decisions]) for i, name in enumerate(FIELDS)}
    return table, np.array(hands, dtype=float)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deals", type=int, default=2000)
    parser.add_argument("--baseline", type=int, default=1000)
    parser.add_argument("--cpu", type=int, default=25)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    model = str(storage.snapshots(storage.RUN)[-1])
    project = configuration.load().examiners.project
    workers = limits.limit(args.cpu, idle=True)
    print(f"模型 {model}，{workers} 個程序", flush=True)
    args.out.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(workers) as pool:
        for name, who, deals in (("ai", model, args.deals), ("efficiency", None, args.baseline)):
            start = time.time()
            table, hands = collect(pool, who, project, deals)
            np.savez_compressed(args.out / f"{name}.npz", hands=hands, **table)
            print(f"{name}: {len(hands)} 局、{len(table['action'])} 個決定，{time.time() - start:.0f} 秒", flush=True)
    (args.out / "meta.json").write_text(json.dumps({"model": model}), encoding="utf-8")


if __name__ == "__main__":
    main()
