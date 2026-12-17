"""評測：一家 AI 對三家考官。同一副牌讓 AI 輪流坐四個位置，抵銷牌運。"""

from __future__ import annotations

from collections.abc import Callable

import mahjong_env as env
import numpy as np

from .rollout import Chooser, Hand

# 輸入牌桌、要出牌的列與這些列的合法動作，回傳動作
Opponent = Callable[["env.Tables", np.ndarray, np.ndarray], np.ndarray]
SEATS = 4


def greedy(tables: "env.Tables", rows: np.ndarray, mask: np.ndarray) -> np.ndarray:
    """Rust 內建的簡單玩家。"""
    return tables.greedy_actions()[rows]


def play(choose: Chooser, opponent: Opponent, first_seed: int, deals: int, threads: int) -> np.ndarray:
    """回傳 [副數, 座位, 3]：AI 的點數、是否胡牌、是否放銃。"""
    seeds = [first_seed + deal for deal in range(deals) for _ in range(SEATS)]
    tables = env.Tables(seeds, True, threads)
    result = np.zeros((deals, SEATS, 3))
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(False)
        mine = seats == index % SEATS
        actions = np.empty(len(index), np.int64)
        if mine.any():
            actions[mine] = choose({k: v[mine] for k, v in observed.items()})[0]
        if not mine.all():
            rows = np.flatnonzero(~mine)
            actions[rows] = opponent(tables, rows, observed["mask"][rows])
        for hand in (Hand(*row) for row in tables.step(actions)):
            seat = hand.table % SEATS
            lost = hand.payer == seat
            result[hand.table // SEATS, seat] = hand.payments[seat], hand.winner == seat, lost
    return result


def report(result: np.ndarray) -> dict[str, float]:
    """error 為平均得分的 95% 誤差範圍；四家實力相同時平均得分為 0。"""
    per_deal = result[:, :, 0].mean(1)
    error = 1.96 * per_deal.std(ddof=1) / np.sqrt(len(per_deal)) if len(per_deal) > 1 else np.inf
    return {
        "hands": int(result.shape[0] * SEATS),
        "points": float(per_deal.mean()),
        "error": float(error),
        "win_rate": float(result[:, :, 1].mean()),
        "deal_in_rate": float(result[:, :, 2].mean()),
    }
