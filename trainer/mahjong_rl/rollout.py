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

# 座位由誰出牌：目前版本、對手池裡的舊版本、專找弱點的 exploiter
MAIN, OLD, EXPLOITER = 0, 1, 2
LEARNERS = (MAIN, EXPLOITER)  # 會從這些座位的決定學習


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
class Turn:
    """一步裡所有要做決定的列；kept 只保留會學習的一方的觀察資料。"""

    tables: np.ndarray
    seats: np.ndarray
    owners: np.ndarray
    kept: dict[int, dict[str, np.ndarray]]
    actions: np.ndarray
    log_probs: np.ndarray
    hands: tuple[Hand, ...]  # 這一步之後結束的局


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
    players: dict[int, Chooser],
    owners: np.ndarray,
    watch: Callable[["env.Tables"], None] = lambda tables: None,
) -> list[Turn]:
    """打到所有牌桌結束。owners[桌, 座位] 是由 players 裡哪一方出牌；watch 在每一步之後呼叫。"""
    missing = set(np.unique(owners).tolist()) - players.keys()
    if missing:
        raise ValueError(f"座位上有沒指定出牌程式的一方：{sorted(missing)}")
    turns = []
    while len(tables):
        index, seats = tables.actors()
        observed = tables.observe(True)
        who = owners[index, seats]
        actions = np.empty(len(index), np.int64)
        log_probs = np.zeros(len(index), np.float32)
        kept = {}
        for side, choose in players.items():
            rows = who == side
            if not rows.any():
                continue
            part = observed if rows.all() else {k: v[rows] for k, v in observed.items()}
            actions[rows], log_probs[rows] = choose(part)
            if side in LEARNERS:
                kept[side] = part
        hands = tuple(Hand(*row) for row in tables.step(actions))
        turns.append(Turn(index, seats, who, kept, actions, log_probs, hands))
        watch(tables)
    return turns


def steps_for(turns: list[Turn], side: int) -> list[Step]:
    """從某一方的角度整理：learner 標出它做的決定。"""
    return [
        Step(t.tables, t.seats, t.owners == side, t.kept.get(side, {}), t.actions, t.log_probs, t.hands)
        for t in turns
    ]


def assign_seats(
    rng: np.random.Generator, tables: int, old_rate: float, old_seats: int, exploiter_rate: float
) -> np.ndarray:
    """回傳 [桌, 座位] 的出牌方。

    exploiter_rate 比例的牌桌由 exploiter 坐 1 家；另外 old_rate 比例的牌桌由舊版本坐 old_seats 家；
    其餘都是目前版本。
    """
    pick = rng.random(tables)
    order = np.argsort(rng.random((tables, 4)), 1)
    exploited = pick < exploiter_rate
    old = (pick >= exploiter_rate) & (pick < exploiter_rate + old_rate)
    owners = np.full((tables, 4), MAIN, np.int8)
    owners[(order < old_seats) & old[:, None]] = OLD
    owners[(order == 0) & exploited[:, None]] = EXPLOITER
    return owners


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
