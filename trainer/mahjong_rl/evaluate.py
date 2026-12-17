"""讓每個歷史版本和考官對打，結果寫入 eval.jsonl。全部評完就等待新版本。"""

from __future__ import annotations

import argparse
import time
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np
import torch

from . import config as configuration
from . import duel, examiners, limits, storage
from .compute import Compute
from .model import Actor
from .rollout import chooser

FIRST_SEED = 2_000_000_000
CHUNK = 25  # 每個程序一次打幾副
IDLE_SECONDS = 60


def pending(run: Path, done: list[dict]) -> list[tuple[Path, str]]:
    """還沒評過的（版本、考官），最新的版本優先。"""
    finished = {(record["snapshot"], record["examiner"]) for record in done}
    return [
        (path, name)
        for path in reversed(storage.snapshots(run))
        for name in examiners.NAMES
        if (path.stem, name) not in finished
    ]


def play_chunk(path: Path, name: str, project: str, seed: int, deals: int) -> np.ndarray:
    torch.set_num_threads(1)
    compute = Compute(torch.device("cpu"))
    saved = storage.load(path, compute.device)
    actor = Actor(**saved["model"])
    actor.load_state_dict(saved["actor"])
    choose = chooser(actor.eval(), compute, greedy=True)
    return duel.play(choose, examiners.load(name, project), seed, deals, 1)


def examine(pool: ProcessPoolExecutor, path: Path, name: str, project: str, deals: int) -> dict:
    jobs = [
        pool.submit(play_chunk, path, name, project, FIRST_SEED + start, min(CHUNK, deals - start))
        for start in range(0, deals, CHUNK)
    ]
    return duel.report(np.concatenate([job.result() for job in jobs]))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpu", type=int, required=True, help="CPU 用量上限（百分比）")
    parser.add_argument("--run", type=Path, default=storage.RUN)
    parser.add_argument("--once", action="store_true", help="評完現有版本就結束")
    args = parser.parse_args()
    cfg = configuration.load().examiners
    log = args.run / "eval.jsonl"
    with ProcessPoolExecutor(limits.limit(args.cpu, idle=True)) as pool:
        while True:
            jobs = pending(args.run, storage.read(log))
            if jobs:
                path, name = jobs[0]
                result = examine(pool, path, name, cfg.project, cfg.deals)
                record = {"time": time.time(), "snapshot": path.stem, "examiner": name, **result}
                storage.append(log, record)
                print(record, flush=True)
            elif args.once:
                return
            else:
                time.sleep(IDLE_SECONDS)


if __name__ == "__main__":
    main()
