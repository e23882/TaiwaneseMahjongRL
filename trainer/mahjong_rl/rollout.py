"""自我對弈：產生完整的對局資料。"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Callable

import mahjong_env as env
import numpy as np
import torch

from .compute import Compute
from .model import Actor

OUTCOMES = ("self_draw", "discard", "rob_kan", "seven_flowers", "exhausted")
OBSERVED = ("planes", "scalars", "mask", "oracle_planes", "oracle_scalars")

# 輸入觀察資料，回傳每列的 (動作, 對數機率)
Chooser = Callable[[dict[str, np.ndarray]], tuple[np.ndarray, np.ndarray]]


@dataclass(frozen=True)
class Hand:
    """一局的結果；欄位順序與 Rust 端一致。"""

    table: int
    dealer: int
    streak: int
    outcome: int
    winner: int
    payer: int
    tai: int
    aborted: bool
    payments: tuple[int, int, int, int]


@dataclass(frozen=True)
class Step:
    tables: np.ndarray
    seats: np.ndarray
    learner: np.ndarray  # 由目前版本做的決定
    observed: dict[str, np.ndarray]  # 只含 learner 的列
    actions: np.ndarray
    log_probs: np.ndarray
    hands: tuple[Hand, ...]  # 這一步之後結束的局


def chooser(actor: Actor, compute: Compute, greedy: bool = False) -> Chooser:
    """greedy 為真時選機率最高的動作，用於評測。"""

    @torch.no_grad()
    def choose(observed: dict[str, np.ndarray]) -> tuple[np.ndarray, np.ndarray]:
        inputs = [torch.from_numpy(observed[k]).to(compute.device) for k in ("planes", "scalars", "mask")]
        with compute.busy():
            log_probs = actor(*inputs)
            if greedy:
                actions = log_probs.argmax(1)
            else:
                noise = -torch.empty_like(log_probs).exponential_().log()
                actions = (log_probs + noise).argmax(1)
            chosen = log_probs.gather(1, actions[:, None]).squeeze(1)
            return actions.cpu().numpy(), chosen.cpu().numpy()

    return choose


def play(
    tables: "env.Tables",
    current: Chooser,
    old: Chooser | None,
    old_seats: np.ndarray,
    watch: Callable[["env.Tables"], None] = lambda tables: None,
) -> list[Step]:
    """打到所有牌桌結束。old_seats[桌, 座位] 為真的位置由舊版本出牌；watch 在每一步之後呼叫。"""
    steps = []
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(True)
        is_old = old_seats[index, seats]
        actions = np.empty(len(index), np.int64)
        log_probs = np.zeros(len(index), np.float32)
        kept = {}
        for choose, rows in ((current, ~is_old), (old, is_old)):
            if not rows.any():
                continue
            part = {k: v[rows] for k, v in observed.items()} if not rows.all() else observed
            actions[rows], log_probs[rows] = choose(part)
            if choose is current:
                kept = part
        hands = tuple(Hand(*row) for row in tables.step(actions))
        steps.append(Step(index, seats, ~is_old, kept, actions, log_probs, hands))
        watch(tables)
    return steps


def assign_old_seats(
    rng: np.random.Generator, tables: int, table_rate: float, seats: int
) -> np.ndarray:
    """隨機挑一部分牌桌，讓舊版本坐其中幾家。"""
    order = np.argsort(rng.random((tables, 4)), 1)
    return (order < seats) & (rng.random(tables) < table_rate)[:, None]


def summarize(hands: list[Hand]) -> dict[str, float]:
    total = len(hands)
    if not total:
        raise ValueError("沒有任何對局結果")
    wins = [h for h in hands if h.winner >= 0]
    return {
        "hands": total,
        "draw_rate": 1 - len(wins) / total,
        "self_draw_rate": sum(h.outcome == 0 for h in hands) / total,
        "mean_tai": sum(h.tai for h in wins) / max(1, len(wins)),
        "mean_streak": sum(h.streak for h in hands) / total,
    }
