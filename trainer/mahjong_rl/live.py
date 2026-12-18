"""把正在打的牌桌輸出給 playground 觀看。沒有人在看時不輸出，觀看失敗也不影響訓練。"""

from __future__ import annotations

import json
import os
import time
from pathlib import Path

import mahjong_env as env
import numpy as np

from .rollout import EXPLOITER, OLD

MAX_TABLES = 256  # 單局練習時桌數更多，只輸出前面這些
INTERVAL_SECONDS = 1.0
WATCHED_SECONDS = 10.0  # playground 有人看時，會持續更新 WATCHING 的時間


class Broadcast:
    """每輪建立一個；`update` 在每一步之後呼叫，`finish` 在這輪打完時呼叫。"""

    def __init__(self, run: Path, iteration: int, stage: str, owners: np.ndarray) -> None:
        self.run = run
        self.about = {"iteration": iteration, "stage": stage}
        shown = owners[:MAX_TABLES]
        self.seats = {"old_seats": (shown == OLD).tolist(), "exploiter_seats": (shown == EXPLOITER).tolist()}
        self.next_at = 0.0

    def update(self, tables: "env.Tables") -> None:
        now = time.monotonic()
        if now < self.next_at:
            return
        self.next_at = now + INTERVAL_SECONDS
        if self._watched():
            self._write(tables, "play")

    def finish(self, tables: "env.Tables") -> None:
        """固定輸出一次，讓更新網路期間才打開頁面的人也看得到這輪的結果。"""
        self._write(tables, "learn")

    def _watched(self) -> bool:
        try:
            return time.time() - (self.run / "WATCHING").stat().st_mtime < WATCHED_SECONDS
        except OSError:
            return False

    def _write(self, tables: "env.Tables", phase: str) -> None:
        data = {
            **self.about,
            "time": time.time(),
            "phase": phase,
            **self.seats,
            "tables": tables.snapshot(MAX_TABLES),
        }
        path = self.run / "live.json"
        temporary = path.with_suffix(".tmp")
        try:
            self.run.mkdir(parents=True, exist_ok=True)
            temporary.write_text(json.dumps(data), encoding="utf-8")
            os.replace(temporary, path)
        except OSError:
            pass  # playground 正好在讀取；下一秒會再輸出，不可因此中斷訓練
