"""對手池：記錄目前版本對每個舊版本與 exploiter 的成績，挑對手時偏向比較難贏的。

成績只從訓練對局本身統計，不用考官，不影響「考官只當考官」。
"""

from __future__ import annotations

import re
from collections.abc import Iterable, Mapping
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from .rollout import MAIN, Hand

FOLDERS = ("snapshots", "exploiters")  # 主模型每小時的版本、退役的 exploiter
NAME = re.compile(r"(snapshots|exploiters)/\d+")


@dataclass(frozen=True)
class Record:
    """目前版本對某個對手的累計：局數，與每局目前版本各家平均點數的總和。"""

    hands: int = 0
    points: float = 0.0


def names(run: Path) -> list[str]:
    """池裡所有對手，依資料夾再依編號排序。"""
    return [f"{folder}/{path.stem}" for folder in FOLDERS for path in sorted((run / folder).glob("*.pt"))]


def path(run: Path, name: str) -> Path:
    if not NAME.fullmatch(name):
        raise ValueError(f"對手名稱不正確：{name}")
    return run / f"{name}.pt"


def score(hands: Iterable[Hand], owners: np.ndarray, side: int) -> tuple[int, float, float]:
    """有 side 坐的牌桌上：局數、目前版本每局平均點數的總和、side 每局平均點數的總和。

    因連莊過多而中止的將，資料不用於訓練，成績也不計。
    """
    count, main, other = 0, 0.0, 0.0
    for hand in hands:
        seats = owners[hand.table]
        if hand.aborted or not (seats == side).any():
            continue
        payments = np.asarray(hand.payments, np.float64)
        count += 1
        main += float(payments[seats == MAIN].mean())
        other += float(payments[seats == side].mean())
    return count, main, other


def from_metrics(rows: Iterable[Mapping]) -> dict[str, Record]:
    """由每輪紀錄重建成績，紀錄檔是唯一的資料來源。"""
    records: dict[str, Record] = {}
    for row in rows:
        if row.get("opponent") and row.get("opponent_hands"):
            hands = int(row["opponent_hands"])
            records = add(records, row["opponent"], hands, float(row["opponent_points"]))
    return records


def add(records: Mapping[str, Record], name: str, hands: int, mean: float) -> dict[str, Record]:
    """加上一輪的成績，回傳新的紀錄；mean 是這輪目前版本每局的平均點數。"""
    old = records.get(name, Record())
    return {**records, name: Record(old.hands + hands, old.points + mean * hands)}


def chances(names: list[str], records: Mapping[str, Record], temperature: float, prior_hands: int) -> np.ndarray:
    """每個對手被挑中的機率。

    平均點數先向 0 收縮（相當於多算 prior_hands 局平手），越難贏的對手機會越大；
    temperature 為 0 時平均挑選。
    """
    if not names:
        return np.zeros(0)
    if temperature <= 0:
        return np.full(len(names), 1 / len(names))
    shrunk = np.array(
        [records.get(n, Record()).points / (records.get(n, Record()).hands + prior_hands) for n in names]
    )
    weights = np.exp(-(shrunk - shrunk.min()) / temperature)
    return weights / weights.sum()
