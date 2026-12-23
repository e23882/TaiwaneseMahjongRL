"""AI 靠什麼拿高分：AI 坐一家、三家 efficiency，記下 AI 每次胡牌當下的牌型與狀況，
算每一項讓胡牌多贏多少點；efficiency 坐同一家當對照。引擎只回傳台數總和，
牌型由胡牌當下的手牌與吃碰判斷（門清不計暗槓、碰碰胡不含已宣告的暗槓，為近似值）。

用法（在專案根目錄）：
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\analyze_scoring.py --deals 3000 --out 資料夾
"""

from __future__ import annotations

import argparse
import json
import sys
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

SEATS, KINDS, EAST, RED, WIN = 4, 34, 27, 31, 73
FIRST_SEED = 7_000_000_000
CHUNK = 25
FACTORS = (
    "自己是莊家", "連莊中（自己是莊）", "放槍的是莊家", "自摸", "門清", "門清自摸",
    "字牌刻（三元牌、門風、圈風）", "兩組以上字牌刻", "混一色", "清一色", "碰碰胡", "有正花", "海底撈月",
)


def shape(p: np.ndarray, s: np.ndarray) -> dict[str, bool | int]:
    """胡牌當下（輪到自己、選了胡）的牌型。"""
    hand = (p[0:4] > 0).sum(0).astype(int)
    ron = bool(s[24])
    if ron and p[5].any():
        hand[p[5].argmax()] += 1
    melded = (p[16].astype(int) // 25)
    tiles = hand + melded
    melds = round(float(s[11]) * 5)
    triplet_melds = int((p[17] > 0).sum())
    suits = [tiles[i * 9:(i + 1) * 9].sum() > 0 for i in range(3)]
    honors = tiles[EAST:].sum() > 0
    seat_wind, round_wind = int(p[7].argmax()), int(p[6].argmax())
    value = [t for t in range(RED, KINDS)] + sorted({seat_wind, round_wind})
    value_sets = sum(tiles[t] >= 3 for t in value)
    pairs = int((hand == 2).sum())
    all_triplets = melds == triplet_melds and pairs == 1 and np.isin(hand, (0, 2, 3)).all()
    concealed = melds == 0
    return {
        "自己是莊家": bool(p[7, EAST]),
        "連莊中（自己是莊）": bool(p[7, EAST]) and round(float(s[2]) * 20) >= 1,
        "自摸": not ron,
        "門清": concealed,
        "門清自摸": concealed and not ron,
        "字牌刻（三元牌、門風、圈風）": value_sets >= 1,
        "兩組以上字牌刻": value_sets >= 2,
        "混一色": sum(suits) == 1 and honors,
        "清一色": sum(suits) == 1 and not honors,
        "碰碰胡": bool(all_triplets),
        "有正花": float(s[22]) > 0,
        "海底撈月": round(float(s[1]) * 64) == 0 and not ron,
        "tai": round(float(s[27]) * 20),
        "streak": round(float(s[2]) * 20),
    }


def play_chunk(model: str | None, project: str, seed: int, deals: int) -> list[dict]:
    torch.set_num_threads(1)
    examiner = examiners.load("efficiency", project)
    choose = None
    if model:
        saved = storage.load(Path(model), torch.device("cpu"))
        actor = Actor(**saved["model"])
        actor.load_state_dict(saved["actor"])
        choose = chooser(actor.eval(), Compute(torch.device("cpu")), greedy=True)
    tables = env.Tables([seed + d for d in range(deals) for _ in range(SEATS)], True, 1)
    pending: dict[int, dict] = {}
    rows: list[dict] = []
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(False)
        mine = seats == index % SEATS
        actions = np.empty(len(index), np.int64)
        if choose is not None and mine.any():
            actions[mine] = choose({k: observed[k][mine] for k in ("planes", "scalars", "mask")})[0]
        others = np.flatnonzero(~mine) if choose is not None else np.arange(len(index))
        if len(others):
            actions[others] = examiner(tables, others, observed["mask"][others])
        for row in np.flatnonzero(mine & (actions == WIN)):
            pending[int(index[row])] = shape(observed["planes"][row], observed["scalars"][row])
        for hand in (Hand(*r) for r in tables.step(actions)):
            seat = hand.table % SEATS
            record = {"points": hand.payments[seat], "won": hand.winner == seat,
                      "dealt_in": hand.payer == seat, "dealer": hand.dealer == seat}
            if hand.winner == seat:
                record |= pending.pop(hand.table, {})
                record["tai"] = hand.tai
                record["放槍的是莊家"] = hand.payer >= 0 and hand.payer == hand.dealer
            rows.append(record)
    return rows


def summarize(rows: list[dict]) -> dict:
    wins = [r for r in rows if r["won"] and "自摸" in r]
    points = np.array([r["points"] for r in wins], float)
    total = sum(r["points"] for r in rows)
    out = {
        "局數": len(rows),
        "每局點數": round(total / len(rows), 2),
        "胡牌率": round(len(wins) / len(rows), 4),
        "胡牌平均點數": round(float(points.mean()), 1),
        "胡牌平均台數": round(float(np.mean([r["tai"] for r in wins])), 2),
        "胡 300 點以上的比例": round(float((points >= 300).mean()), 4),
        "因素": {},
    }
    for factor in FACTORS:
        has = np.array([bool(r[factor]) for r in wins])
        if has.sum() < 20 or (~has).sum() < 20:
            continue
        extra = points[has].mean() - points[~has].mean()
        out["因素"][factor] = {
            "胡牌中出現比例": round(float(has.mean()), 4),
            "有此項的胡牌平均點數": round(float(points[has].mean()), 1),
            "沒有此項的平均點數": round(float(points[~has].mean()), 1),
            "每局多贏的點數（出現比例×胡牌率×點數差）": round(float(has.mean() * out["胡牌率"] * extra), 2),
        }
    return out


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deals", type=int, default=3000)
    parser.add_argument("--cpu", type=int, default=25)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    model = str(storage.snapshots(storage.RUN)[-1])
    project = configuration.load().examiners.project
    args.out.mkdir(parents=True, exist_ok=True)
    result = {"model": Path(model).stem}
    with ProcessPoolExecutor(limits.limit(args.cpu, idle=True)) as pool:
        for name, who in (("ai", model), ("efficiency", None)):
            jobs = [pool.submit(play_chunk, who, project, FIRST_SEED + s, min(CHUNK, args.deals - s))
                    for s in range(0, args.deals, CHUNK)]
            rows = [r for job in jobs for r in job.result()]
            result[name] = summarize(rows)
            print(name, json.dumps(result[name], ensure_ascii=False), flush=True)
    (args.out / "scoring.json").write_text(json.dumps(result, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
