"""PPO：由對局資料計算優勢，並更新網路。獎勵只有實際輸贏的點數。"""

from __future__ import annotations

import math
from dataclasses import dataclass

import numpy as np
import torch
from torch.nn import functional as F

from .compute import Compute
from .config import Ppo
from .model import Actor, Critic
from .rollout import OBSERVED, Step

VALUE_BATCH = 16384


@dataclass(frozen=True)
class Batch:
    observed: dict[str, np.ndarray]
    actions: np.ndarray
    log_probs: np.ndarray
    advantages: np.ndarray
    returns: np.ndarray

    def __len__(self) -> int:
        return len(self.actions)


def advantages(
    steps: list[Step], values: np.ndarray, tables: int, scale: float, lam: float
) -> np.ndarray:
    """由後往前計算每個決定的優勢，順序與各步的 learner 列相同。

    每桌都從頭打到尾，所以結尾之後的價值為 0。點數記在該座位之前最近的一次決定上。
    """
    result = np.empty(len(values), np.float32)
    next_value, next_gain, reward = (np.zeros((tables, 4), np.float32) for _ in range(3))
    end = len(values)
    for step in reversed(steps):
        for hand in step.hands:
            reward[hand.table] += np.asarray(hand.payments, np.float32) / scale
        where = step.tables[step.learner], step.seats[step.learner]
        start = end - len(where[0])
        value = values[start:end]
        gain = reward[where] + next_value[where] - value + lam * next_gain[where]
        result[start:end] = gain
        next_value[where], next_gain[where], reward[where] = value, gain, 0
        end = start
    return result


@torch.no_grad()
def estimate(critic: Critic, observed: dict[str, np.ndarray], compute: Compute) -> np.ndarray:
    names = ("planes", "scalars", "oracle_planes", "oracle_scalars")
    parts = []
    for start in range(0, len(observed["planes"]), VALUE_BATCH):
        rows = slice(start, start + VALUE_BATCH)
        with compute.busy():
            inputs = (torch.from_numpy(observed[n][rows]).to(compute.device) for n in names)
            parts.append(critic(*inputs).cpu().numpy())
    return np.concatenate(parts)


def make_batch(
    steps: list[Step], tables: int, critic: Critic, settings: Ppo, compute: Compute
) -> Batch:
    """合併資料。因連莊過多而中止的將，整將都不使用。"""
    used = [s for s in steps if s.learner.any()]
    observed = {k: np.concatenate([s.observed[k] for s in used]) for k in OBSERVED}
    values = estimate(critic, observed, compute)
    gains = advantages(steps, values, tables, settings.reward_scale, settings.gae_lambda)
    aborted = np.zeros(tables, bool)
    for step in steps:
        for hand in step.hands:
            aborted[hand.table] |= hand.aborted
    keep = ~aborted[np.concatenate([s.tables[s.learner] for s in used])]
    if not keep.all():
        observed = {k: v[keep] for k, v in observed.items()}
    return Batch(
        observed,
        np.concatenate([s.actions[s.learner] for s in used])[keep],
        np.concatenate([s.log_probs[s.learner] for s in used])[keep],
        gains[keep],
        (gains + values)[keep],
    )


def _step(
    actor: Actor,
    critic: Critic,
    optimizer: torch.optim.Optimizer,
    batch: Batch,
    gains: np.ndarray,
    rows: np.ndarray,
    settings: Ppo,
    compute: Compute,
) -> tuple[float, float, float, float]:
    """更新一小批，回傳（出牌損失、評分損失、熵、KL）。"""
    seen = {k: torch.from_numpy(v[rows]).to(compute.device) for k, v in batch.observed.items()}
    action, old, gain, target = (
        torch.from_numpy(v[rows]).to(compute.device)
        for v in (batch.actions, batch.log_probs, gains, batch.returns)
    )
    optimizer.zero_grad(set_to_none=True)
    log_probs = actor(seen["planes"], seen["scalars"], seen["mask"])
    change = log_probs.gather(1, action[:, None]).squeeze(1) - old
    ratio = change.exp()
    clipped = ratio.clamp(1 - settings.clip, 1 + settings.clip)
    policy_loss = -torch.minimum(ratio * gain, clipped * gain).mean()
    entropy = -(log_probs.exp() * log_probs).sum(1).mean()
    (policy_loss - settings.entropy * entropy).backward()
    # 出牌網路的中間結果已釋放，再算評分網路，顯示卡記憶體只需一半
    value = critic(seen["planes"], seen["scalars"], seen["oracle_planes"], seen["oracle_scalars"])
    value_loss = F.smooth_l1_loss(value, target)
    value_loss.backward()
    for network in (actor, critic):
        torch.nn.utils.clip_grad_norm_(network.parameters(), settings.max_grad_norm)
    optimizer.step()
    kl = (ratio - 1 - change).mean()
    return tuple(torch.stack([policy_loss, value_loss, entropy, kl]).detach().tolist())


def update(
    actor: Actor,
    critic: Critic,
    optimizer: torch.optim.Optimizer,
    batch: Batch,
    settings: Ppo,
    compute: Compute,
    rng: np.random.Generator,
) -> dict[str, float]:
    spread = batch.advantages.std() + 1e-8
    normalized = (batch.advantages - batch.advantages.mean()) / spread
    size = min(settings.minibatch, len(batch))
    logs: list[tuple[float, ...]] = []
    parameters = [*actor.parameters(), *critic.parameters()]
    for _ in range(settings.epochs):
        order = rng.permutation(len(batch))
        for start in range(0, len(batch) - size + 1, size):
            rows = order[start : start + size]
            with compute.busy():
                logs.append(
                    _step(actor, critic, optimizer, batch, normalized, rows, settings, compute)
                )
        if np.mean([log[3] for log in logs[-(len(batch) // size) :]]) > settings.target_kl:
            break
    if not all(torch.isfinite(p).all() for p in parameters):
        raise FloatingPointError("網路參數出現無效數值，停止訓練以保留上一個存檔")
    names = ("policy_loss", "value_loss", "entropy", "kl")
    explained = 1 - np.var(batch.advantages) / (np.var(batch.returns) + 1e-8)
    return dict(zip(names, np.mean(logs, 0).tolist())) | {"explained": float(explained)}


def learning_rate(settings: Ppo, hands: int) -> float:
    """依累計局數，從 learning_rate 以餘弦曲線降到 final_learning_rate。"""
    span = settings.decay_end_hands - settings.decay_start_hands
    done = min(max((hands - settings.decay_start_hands) / span, 0.0), 1.0)
    if done == 1.0:
        return settings.final_learning_rate
    eased = (1 + math.cos(math.pi * done)) / 2
    return settings.final_learning_rate + (settings.learning_rate - settings.final_learning_rate) * eased
