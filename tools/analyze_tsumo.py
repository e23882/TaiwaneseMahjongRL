"""AI 怎麼拿到自摸：AI 坐一家、三家 efficiency，記下 AI 每局第一次「打出一張就聽牌」當下的狀況
（剩幾張可胡、牌牆剩幾張、吃碰幾次、幾家對手已聽牌、是否莊家），對照那局最後是不是自摸；
另外統計聽牌時的選擇：是否選剩最多張可胡的聽法、聽牌後有沒有為了防守拆掉、有胡不胡、換更好的聽。
efficiency 坐同一家當對照。

用法（在專案根目錄）：
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\analyze_tsumo.py --deals 2000 --out 資料夾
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

SEATS, KINDS, EAST, WIN, PASS = 4, 34, 27, 73, 74
FIRST_SEED = 8_000_000_000
CHUNK = 25
SELF_DRAW = 0


def threats(oracle: np.ndarray) -> int:
    return int(sum(oracle[k * 6 + 4].any() for k in range(3)))


def new_hand() -> dict:
    return {"first": None, "broke": False, "declined": 0, "improved": False, "waits": None}


def note(track: dict, p: np.ndarray, s: np.ndarray, m: np.ndarray, o: np.ndarray, a: int) -> None:
    """記一次自己的決策。"""
    if bool(m[WIN]) and a != WIN:
        track["declined"] += 1
    if a >= KINDS or round(float(s[0]) * 8) != 0:
        return
    live = int(p[13, a]) // 2 if p[12, a] else -1
    options = sorted({int(p[13, t]) // 2 for t in range(KINDS) if p[12, t]})
    if track["first"] is None:
        if live < 0:
            return
        track["first"] = {
            "live": live, "best": options[-1], "choice": len(options) > 1,
            "draws": round(float(s[1]) * 64), "melds": round(float(s[11]) * 5),
            "threats": threats(o), "dealer": bool(p[7, EAST]),
        }
        track["waits"] = live
        return
    if live < 0:
        track["broke"] = True
    elif live > track["waits"]:
        track["improved"] = True
        track["waits"] = live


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
    tracks: dict[int, dict] = {}
    rows: list[dict] = []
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
        for row in np.flatnonzero(mine):
            track = tracks.setdefault(int(index[row]), new_hand())
            note(track, observed["planes"][row], observed["scalars"][row], observed["mask"][row],
                 observed["oracle_planes"][row], int(actions[row]))
        for hand in (Hand(*r) for r in tables.step(actions)):
            seat = hand.table % SEATS
            track = tracks.pop(hand.table, new_hand())
            won = hand.winner == seat
            rows.append(track | {
                "tsumo": won and hand.outcome == SELF_DRAW, "ron": won and hand.outcome != SELF_DRAW,
                "dealt_in": hand.payer == seat, "points": hand.payments[seat],
            })
    return rows


def rate(rows: list[dict], key: str = "tsumo") -> dict:
    return {"n": len(rows), "自摸率": round(float(np.mean([r[key] for r in rows])), 4) if rows else None}


def buckets(tenpai: list[dict], field: str, edges: list[tuple[str, int, int]]) -> dict:
    return {name: rate([r for r in tenpai if lo <= r["first"][field] <= hi]) for name, lo, hi in edges}


def summarize(rows: list[dict]) -> dict:
    tenpai = [r for r in rows if r["first"]]
    choice = [r for r in tenpai if r["first"]["choice"]]
    return {
        "局數": len(rows),
        "自摸率（每局）": round(float(np.mean([r["tsumo"] for r in rows])), 4),
        "放槍胡率（每局）": round(float(np.mean([r["ron"] for r in rows])), 4),
        "聽牌率（每局）": round(len(tenpai) / len(rows), 4),
        "聽牌後自摸率": rate(tenpai),
        "聽牌時牌牆平均剩幾張": round(float(np.mean([r["first"]["draws"] for r in tenpai])), 1),
        "聽牌時平均剩幾張可胡": round(float(np.mean([r["first"]["live"] for r in tenpai])), 2),
        "有多種聽法時選剩最多張的比例": round(float(np.mean(
            [r["first"]["live"] == r["first"]["best"] for r in choice])), 4),
        "聽牌後拆掉的比例": round(float(np.mean([r["broke"] for r in tenpai])), 4),
        "聽牌後換成更多張的比例": round(float(np.mean([r["improved"] for r in tenpai])), 4),
        "有胡不胡的次數": int(sum(r["declined"] for r in rows)),
        "依剩幾張可胡": buckets(tenpai, "live", [("0-2", 0, 2), ("3-4", 3, 4), ("5-6", 5, 6),
                                                  ("7-8", 7, 8), ("9+", 9, 99)]),
        "依聽牌時牌牆剩幾張": buckets(tenpai, "draws", [("40+", 40, 99), ("25-39", 25, 39),
                                                         ("12-24", 12, 24), ("0-11", 0, 11)]),
        "依吃碰次數": buckets(tenpai, "melds", [("0（門清）", 0, 0), ("1", 1, 1), ("2", 2, 2), ("3+", 3, 9)]),
        "依已聽牌的對手數": buckets(tenpai, "threats", [("0", 0, 0), ("1", 1, 1), ("2+", 2, 3)]),
        "依是否莊家": {"莊家": rate([r for r in tenpai if r["first"]["dealer"]]),
                    "閒家": rate([r for r in tenpai if not r["first"]["dealer"]])},
        "依聽牌後是否拆掉": {"有拆": rate([r for r in tenpai if r["broke"]]),
                       "沒拆": rate([r for r in tenpai if not r["broke"]])},
        "依聽牌後是否換更好的聽": {"有換": rate([r for r in tenpai if r["improved"]]),
                          "沒換": rate([r for r in tenpai if not r["improved"]])},
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deals", type=int, default=2000)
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
    (args.out / "tsumo.json").write_text(json.dumps(result, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
