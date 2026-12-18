"""讀取 config.toml，缺少或多出的項目都會報錯。"""

from __future__ import annotations

from dataclasses import dataclass, fields
from pathlib import Path

import tomli

ROOT = Path(__file__).resolve().parents[2]
DEFAULT = ROOT / "trainer" / "config.toml"


@dataclass(frozen=True)
class Schedule:
    light_days: tuple[int, ...]
    light_start: int
    light_end: int
    light_cpu_percent: int
    light_gpu_percent: int
    full_cpu_percent: int
    full_gpu_percent: int


@dataclass(frozen=True)
class Model:
    channels: int
    blocks: int


@dataclass(frozen=True)
class SelfPlay:
    practice_tables: int
    match_tables: int
    switch_draw_rate: float
    switch_window: int
    old_table_rate: float
    old_seats: int
    pool_temperature: float
    pool_prior_hands: int
    exploiter_table_rate: float
    exploiter_hours: float


@dataclass(frozen=True)
class Ppo:
    learning_rate: float
    final_learning_rate: float
    decay_start_hands: int
    decay_end_hands: int
    clip: float
    entropy: float
    gae_lambda: float
    epochs: int
    minibatch: int
    max_grad_norm: float
    target_kl: float
    reward_scale: float


@dataclass(frozen=True)
class Storage:
    snapshot_minutes: int
    quick_eval_every: int
    quick_eval_deals: int


@dataclass(frozen=True)
class Examiners:
    project: str
    deals: int


@dataclass(frozen=True)
class Config:
    schedule: Schedule
    model: Model
    selfplay: SelfPlay
    ppo: Ppo
    storage: Storage
    examiners: Examiners


SECTIONS = {
    "schedule": Schedule,
    "model": Model,
    "selfplay": SelfPlay,
    "ppo": Ppo,
    "storage": Storage,
    "examiners": Examiners,
}


def parse(text: str) -> Config:
    data = tomli.loads(text)
    if set(data) != set(SECTIONS):
        raise ValueError(f"設定檔的段落應為 {sorted(SECTIONS)}，目前是 {sorted(data)}")
    sections = {}
    for name, kind in SECTIONS.items():
        expected = {field.name for field in fields(kind)}
        if set(data[name]) != expected:
            raise ValueError(f"[{name}] 的項目不符：{sorted(set(data[name]) ^ expected)}")
        values = {k: tuple(v) if isinstance(v, list) else v for k, v in data[name].items()}
        sections[name] = kind(**values)
    config = Config(**sections)
    schedule = config.schedule
    if not 0 <= schedule.light_start < schedule.light_end <= 24:
        raise ValueError("light_start 必須早於 light_end，且都在 0 到 24 之間")
    for percent in _percents(schedule):
        if not 1 <= percent <= 100:
            raise ValueError("CPU 與顯示卡的比例必須是 1 到 100")
    ppo = config.ppo
    if not 0 < ppo.final_learning_rate <= ppo.learning_rate:
        raise ValueError("final_learning_rate 必須大於 0，且不大於 learning_rate")
    if not 0 <= ppo.decay_start_hands < ppo.decay_end_hands:
        raise ValueError("decay_start_hands 必須小於 decay_end_hands")
    selfplay = config.selfplay
    if not 0 <= selfplay.old_seats <= 3:
        raise ValueError("old_seats 必須是 0 到 3，至少留一家給目前版本")
    rates = (selfplay.old_table_rate, selfplay.exploiter_table_rate)
    if min(rates) < 0 or sum(rates) > 1:
        raise ValueError("old_table_rate 與 exploiter_table_rate 不可為負，合計不可超過 1")
    if selfplay.pool_temperature < 0 or selfplay.pool_prior_hands < 0 or selfplay.exploiter_hours <= 0:
        raise ValueError("pool_temperature、pool_prior_hands 不可為負，exploiter_hours 必須大於 0")
    return config


def _percents(schedule: Schedule) -> tuple[int, ...]:
    return (
        schedule.light_cpu_percent,
        schedule.light_gpu_percent,
        schedule.full_cpu_percent,
        schedule.full_gpu_percent,
    )


def load(path: Path = DEFAULT) -> Config:
    return parse(path.read_text(encoding="utf-8"))
