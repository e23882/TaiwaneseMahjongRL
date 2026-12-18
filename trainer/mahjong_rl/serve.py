"""替 playground 出牌：每行讀入一個局面，回覆一個動作及各合法動作的機率。

只用 CPU，不佔訓練的顯示卡。

只讀 snapshots 裡的歷史版本。latest.pt 每輪都會被取代，讀取時可能讓訓練存檔失敗。
"""

from __future__ import annotations

import argparse
import json
import sys
from functools import lru_cache
from pathlib import Path

import mahjong_env as env
import numpy as np
import torch

from . import storage
from .model import KINDS, Actor

THREADS = 2


@lru_cache(maxsize=8)
def load(path: Path) -> Actor:
    saved = storage.load(path, torch.device("cpu"))
    actor = Actor(**saved["model"])
    actor.load_state_dict(saved["actor"])
    return actor.eval()


@torch.no_grad()
def probabilities(actor: Actor, observed: dict[str, np.ndarray]) -> list[dict]:
    """合法動作與機率，由高到低；同機率時編號小的在前，與 argmax 選的一致。"""
    inputs = [torch.from_numpy(observed[k]) for k in ("planes", "scalars", "mask")]
    chances = actor(*inputs)[0].exp().tolist()
    legal = np.flatnonzero(observed["mask"][0])
    ranked = sorted(legal.tolist(), key=lambda a: (-chances[a], a))
    return [{"action": a, "probability": chances[a]} for a in ranked]


def answer(run: Path, request: dict) -> dict:
    """失敗時回傳 error，讓 playground 顯示原因。"""
    try:
        version = request["version"]
        if not version.isdigit():
            raise ValueError(f"版本名稱不正確：{version}")
        observed = {
            "planes": np.array(request["planes"], np.uint8).reshape(1, env.PLANES, KINDS),
            "scalars": np.array(request["scalars"], np.float32).reshape(1, env.SCALARS),
            "mask": np.array(request["mask"], np.bool_).reshape(1, env.ACTIONS),
        }
        options = probabilities(load(run / "snapshots" / f"{version}.pt"), observed)
        return {"action": options[0]["action"], "options": options}
    except Exception as error:  # 任何錯誤都要回覆，否則對方會一直等
        return {"error": f"{type(error).__name__}: {error}"}


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--run", type=Path, default=storage.RUN)
    run = parser.parse_args().run
    torch.set_num_threads(THREADS)
    for line in sys.stdin:
        print(json.dumps(answer(run, json.loads(line)), ensure_ascii=False), flush=True)


if __name__ == "__main__":
    main()
