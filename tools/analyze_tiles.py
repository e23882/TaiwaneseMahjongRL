"""AI 怎麼看每一張牌：記下 AI 出牌時對每張牌的機率，看它偏好留哪些牌、丟哪些牌，
以及字牌外面已出現幾張時，丟的意願有沒有不同（是否會利用剩餘張數）。
對照組是 efficiency 考官坐同一家時的選擇。危險牌用 oracle 判斷，AI 出牌時看不到。

用法（在專案根目錄）：
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\analyze_tiles.py collect --out 資料夾
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\analyze_tiles.py report --out 資料夾
"""

from __future__ import annotations

import argparse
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
from mahjong_rl.model import Actor  # noqa: E402

SEATS, KINDS, EAST, RED = 4, 34, 27, 31
FIRST_SEED = 4_000_000_000
CHUNK = 25
SEAT_BASE = 16


def record(observed: dict, rows: np.ndarray, chosen: np.ndarray) -> dict[str, np.ndarray]:
    """出牌決定的局面；chosen 為各牌的機率（AI）或只在選中的牌為 1（考官）。"""
    p, s, o = observed["planes"][rows], observed["scalars"][rows], observed["oracle_planes"][rows]
    danger = np.zeros((len(rows), KINDS), bool)
    threats = np.zeros(len(rows), np.int8)
    for other in range(3):
        waits = o[:, other * 6 + 4] > 0
        passed = p[:, SEAT_BASE + (other + 1) * 6 + 5] > 0
        danger |= waits & ~passed
        threats += waits.any(1)
    return {
        "chosen": chosen.astype(np.float16),
        "hand": (p[:, 0:4] > 0).sum(1).astype(np.int8),
        "unseen": (p[:, 8:12] > 0).sum(1).astype(np.int8),
        "legal": observed["mask"][rows][:, :KINDS],
        "efficient": p[:, 12] > 0,
        "danger": danger,
        "threats": threats,
        "seat_wind": p[:, 7].argmax(1).astype(np.int8),
        "round_wind": p[:, 6].argmax(1).astype(np.int8),
        "draws_left": np.rint(s[:, 1] * 64).astype(np.int8),
    }


def play_chunk(model: str | None, project: str, seed: int, deals: int) -> dict[str, np.ndarray]:
    torch.set_num_threads(1)
    examiner = examiners.load("efficiency", project)
    actor = None
    if model:
        saved = storage.load(Path(model), torch.device("cpu"))
        actor = Actor(**saved["model"])
        actor.load_state_dict(saved["actor"])
        actor.eval()
    tables = env.Tables([seed + d for d in range(deals) for _ in range(SEATS)], True, 1)
    parts: list[dict[str, np.ndarray]] = []
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(True)
        mine = seats == index % SEATS
        actions = np.empty(len(index), np.int64)
        probs = None
        if actor is not None and mine.any():
            with torch.no_grad():
                inputs = [torch.from_numpy(observed[k][mine]) for k in ("planes", "scalars", "mask")]
                log_probs = actor(*inputs)
            actions[mine] = log_probs.argmax(1).numpy()
            probs = log_probs.exp().numpy()
        others = np.flatnonzero(~mine) if actor is not None else np.arange(len(index))
        if len(others):
            actions[others] = examiner(tables, others, observed["mask"][others])
        rows = np.flatnonzero(mine)
        turn = (observed["scalars"][rows, 24] == 0) & (actions[rows] < KINDS)
        if turn.any():
            if probs is not None:
                chosen = probs[turn][:, :KINDS]
            else:
                chosen = np.eye(KINDS)[actions[rows][turn]]
            parts.append(record(observed, rows[turn], chosen))
        tables.step(actions)
    return {k: np.concatenate([part[k] for part in parts]) for k in parts[0]}


def collect(args: argparse.Namespace) -> None:
    model = str(storage.snapshots(storage.RUN)[-1])
    project = configuration.load().examiners.project
    args.out.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(limits.limit(args.cpu, idle=True)) as pool:
        for name, who, deals in (("ai", model, args.deals), ("efficiency", None, args.baseline)):
            jobs = [pool.submit(play_chunk, who, project, FIRST_SEED + s, min(CHUNK, deals - s))
                    for s in range(0, deals, CHUNK)]
            results = [job.result() for job in jobs]
            data = {k: np.concatenate([r[k] for r in results]) for k in results[0]}
            np.savez_compressed(args.out / f"{name}.npz", **data)
            print(f"{name}：{len(data['chosen'])} 個出牌決定（模型 {Path(model).stem}）", flush=True)


def tile_class(tile: int, seat_wind: np.ndarray, round_wind: np.ndarray) -> np.ndarray:
    if tile >= RED:
        return np.full(seat_wind.shape, "三元牌", object)
    if tile >= EAST:
        seat, rnd = seat_wind == tile, round_wind == tile
        return np.where(seat & rnd, "門風＋圈風", np.where(seat, "門風", np.where(rnd, "圈風", "客風")))
    rank = tile % 9 + 1
    name = {1: "1、9", 9: "1、9", 2: "2、8", 8: "2、8", 3: "3、7", 7: "3、7", 4: "4、6", 6: "4、6", 5: "5"}[rank]
    return np.full(seat_wind.shape, name, object)


def lifts(d: dict[str, np.ndarray], keep: np.ndarray, label) -> dict[str, tuple[float, int]]:
    """在同樣維持最低向聽的選項中，每類牌被丟的傾向：1 為平均，大於 1 偏向丟、小於 1 偏向留。"""
    options = d["legal"] & d["efficient"] & keep[:, None] if keep.ndim == 1 else d["legal"] & d["efficient"] & keep
    count = options.sum(1)
    sums: dict[str, list[float]] = {}
    for tile in range(KINDS):
        rows = options[:, tile] & (count >= 2)
        if not rows.any():
            continue
        values = d["chosen"][rows, tile].astype(float) * count[rows]
        for name, value in zip(label(tile, d, rows), values):
            sums.setdefault(name, []).append(value)
    return {k: (round(float(np.mean(v)), 2), len(v)) for k, v in sums.items()}


def report(args: argparse.Namespace) -> None:
    data = {n: dict(np.load(args.out / f"{n}.npz")) for n in ("ai", "efficiency")}
    single = lambda d: d["hand"] == 1  # noqa: E731

    def by_class(tile, d, rows):
        return tile_class(tile, d["seat_wind"][rows], d["round_wind"][rows])

    def by_unseen(tile, d, rows):
        threat = np.where(d["threats"][rows] > 0, "有人聽牌", "沒人聽牌")
        return [f"字牌單張，外面還有 {u} 張沒出現（{t}）" for u, t in zip(d["unseen"][rows, tile], threat)]

    sections = (
        ("一、各類單張牌被丟的傾向（1 為平均；越小越想留）", single, by_class, lambda t: True),
        ("二、字牌單張：外面還剩幾張沒出現", single, by_unseen, lambda t: t >= EAST),
    )
    for title, mask, label, wanted in sections:
        print(f"\n{title}")
        results = {}
        for name, d in data.items():
            keep = mask(d) & np.array([wanted(t) for t in range(KINDS)])[None, :]
            results[name] = lifts(d, keep, label)
        for key in sorted(results["ai"]):
            ai, ef = results["ai"][key], results["efficiency"].get(key, (None, 0))
            print(f"  {key:34s} AI {ai[0]!s:>5} (n={ai[1]:>6})   efficiency {ef[0]!s:>5} (n={ef[1]:>6})")
    print("\n三、外面已出完（剩 0 張）的字牌單張，oracle 顯示的危險比例（應為 0）")
    d = data["ai"]
    honors = np.zeros(KINDS, bool)
    honors[EAST:] = True
    dead = (d["hand"] == 1) & (d["unseen"] == 0) & honors
    print(f"  {float(d['danger'][dead].mean()):.4f}（n={int(dead.sum())}）")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("collect", "report"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--deals", type=int, default=3000)
    parser.add_argument("--baseline", type=int, default=2000)
    parser.add_argument("--cpu", type=int, default=25)
    args = parser.parse_args()
    collect(args) if args.command == "collect" else report(args)


if __name__ == "__main__":
    main()
