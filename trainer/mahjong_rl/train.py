"""訓練主程式。每一輪結束都存檔，可以隨時中斷再接續。"""

from __future__ import annotations

import argparse
import json
import os
import time
from dataclasses import asdict, dataclass, replace
from pathlib import Path

import mahjong_env as env
import numpy as np
import torch

from . import config as configuration
from . import duel, limits, pool, ppo, storage
from .compute import Compute, pick
from .config import Config
from .exploiter import Exploiter, adam
from .live import Broadcast
from .model import Actor, Critic
from .rollout import EXPLOITER, MAIN, OLD, Chooser, assign_seats, chooser, play, steps_for, summarize

QUICK_EVAL_SEED = 1_000_000_000  # 訓練用的種子是 63 位元亂數，評測固定用這一段


@dataclass(frozen=True)
class Progress:
    iteration: int = 0
    stage: str = "practice"  # practice 單局、match 整將
    draw_rates: tuple[float, ...] = ()
    decisions: int = 0
    hands: int = 0
    seconds: float = 0.0  # 累計訓練時間


def advance(
    progress: Progress, stats: dict[str, float], decisions: int, seconds: float, cfg: Config
) -> Progress:
    """更新進度；流局率連續幾輪夠低時，由單局改為整將，之後不再改回。"""
    window = cfg.selfplay.switch_window
    rates = (*progress.draw_rates, stats["draw_rate"])[-window:]
    ready = len(rates) == window and np.mean(rates) < cfg.selfplay.switch_draw_rate
    return replace(
        progress,
        iteration=progress.iteration + 1,
        stage="match" if ready else progress.stage,
        draw_rates=rates,
        decisions=progress.decisions + decisions,
        hands=progress.hands + int(stats["hands"]),
        seconds=progress.seconds + seconds,
    )


class Trainer:
    """持有網路與最佳化器；這兩者由 PyTorch 就地更新。"""

    def __init__(self, cfg: Config, run: Path, compute: Compute, threads: int) -> None:
        self.cfg, self.run, self.compute, self.threads = cfg, run, compute, threads
        size = asdict(cfg.model)
        self.actor = Actor(**size).to(compute.device)
        self.critic = Critic(**size).to(compute.device)
        self.optimizer = adam(self.actor, self.critic, cfg.ppo.learning_rate)
        self.rng = np.random.default_rng()
        self.progress = Progress()
        self.records = pool.from_metrics(storage.read(run / "metrics.jsonl"))
        self.exploiter: Exploiter | None = None
        latest = run / "latest.pt"
        if latest.exists():
            self._restore(storage.load(latest, compute.device))
        if self._uses_exploiter() and (run / "exploiter.pt").exists():
            self.exploiter = Exploiter(cfg, run, compute.device, (self.actor, self.critic))

    def _restore(self, saved: dict) -> None:
        if saved["model"] != asdict(self.cfg.model):
            raise ValueError(f"存檔的網路大小是 {saved['model']}，與設定檔不同")
        self.actor.load_state_dict(saved["actor"])
        self.critic.load_state_dict(saved["critic"])
        self.optimizer.load_state_dict(saved["optimizer"])
        fields = saved["progress"]
        self.progress = Progress(**{**fields, "draw_rates": tuple(fields["draw_rates"])})

    def save(self) -> None:
        progress = {**asdict(self.progress), "draw_rates": list(self.progress.draw_rates)}
        common = {
            "model": asdict(self.cfg.model),
            "actor": self.actor.state_dict(),
            "progress": progress,
        }
        critic, optimizer = self.critic.state_dict(), self.optimizer.state_dict()
        storage.save(self.run / "latest.pt", {**common, "critic": critic, "optimizer": optimizer})
        interval = self.cfg.storage.snapshot_minutes * 60
        if self.progress.seconds >= len(storage.snapshots(self.run)) * interval:
            storage.save(self.run / "snapshots" / f"{self.progress.iteration:07d}.pt", common)
        if self.exploiter:
            self.exploiter.save()

    def _uses_exploiter(self) -> bool:
        return self.cfg.selfplay.exploiter_table_rate > 0

    def _chances(self) -> tuple[list[str], np.ndarray]:
        names = pool.names(self.run)
        selfplay = self.cfg.selfplay
        return names, pool.chances(names, self.records, selfplay.pool_temperature, selfplay.pool_prior_hands)

    def _opponent(self) -> tuple[str | None, Chooser | None]:
        """依對手池的機率挑一個舊版本或退役的 exploiter；池裡還沒有就回傳 None。"""
        names, chances = self._chances()
        if not names:
            return None, None
        name = names[self.rng.choice(len(names), p=chances)]
        saved = storage.load(pool.path(self.run, name), self.compute.device)
        actor = Actor(**saved["model"]).to(self.compute.device)
        actor.load_state_dict(saved["actor"])
        return name, chooser(actor.eval(), self.compute)

    def _write_pool(self) -> None:
        """給狀態頁看的對手池；寫入失敗不影響訓練。"""
        names, chances = self._chances()
        rows = []
        for name, chance in zip(names, chances):
            record = self.records.get(name, pool.Record())
            mean = record.points / record.hands if record.hands else None
            rows.append({"name": name, "hands": record.hands, "points": mean, "chance": float(chance)})
        path = self.run / "pool.json"
        try:
            path.with_suffix(".tmp").write_text(json.dumps(rows), encoding="utf-8")
            os.replace(path.with_suffix(".tmp"), path)
        except OSError:
            pass

    def iterate(self) -> dict[str, float | int | str]:
        start = time.perf_counter()
        selfplay, stage = self.cfg.selfplay, self.progress.stage
        single = stage == "practice"
        count = selfplay.practice_tables if single else selfplay.match_tables
        name, old = self._opponent()
        if not single and self._uses_exploiter() and self.exploiter is None:
            self.exploiter = Exploiter(self.cfg, self.run, self.compute.device, (self.actor, self.critic))
        exploiter = None if single else self.exploiter
        owners = assign_seats(
            self.rng,
            count,
            selfplay.old_table_rate if old else 0.0,
            selfplay.old_seats,
            selfplay.exploiter_table_rate if exploiter else 0.0,
        )
        players = {MAIN: chooser(self.actor, self.compute)}
        if old:
            players[OLD] = old
        if exploiter:
            players[EXPLOITER] = chooser(exploiter.actor, self.compute)
        tables = env.Tables(self.rng.integers(0, 2**63, count).tolist(), single, self.threads)
        live = Broadcast(self.run, self.progress.iteration + 1, stage, owners)
        turns = play(tables, players, owners, live.update)
        live.finish(tables)
        played = time.perf_counter()
        hands = [hand for turn in turns for hand in turn.hands]
        stats = summarize(hands)
        settings = self.cfg.ppo
        batch = ppo.make_batch(steps_for(turns, MAIN), count, self.critic, settings, self.compute)
        exploited = exploiter is not None and bool((owners == EXPLOITER).any())
        side_batch = (
            ppo.make_batch(steps_for(turns, EXPLOITER), count, exploiter.critic, settings, self.compute)
            if exploited
            else None
        )
        del turns
        rate = ppo.learning_rate(settings, self.progress.hands)
        losses = self._learn(self.actor, self.critic, self.optimizer, batch, rate)
        if exploiter and side_batch is not None:
            self._learn(exploiter.actor, exploiter.critic, exploiter.optimizer, side_batch, rate)
        end = time.perf_counter()
        self.progress = advance(self.progress, stats, len(batch), end - start, self.cfg)
        record = {
            "iteration": self.progress.iteration,
            "stage": stage,
            "hours": self.progress.seconds / 3600,
            "total_hands": self.progress.hands,
            "decisions": len(batch),
            "play_seconds": played - start,
            "update_seconds": end - played,
            "aborted_matches": sum(hand.aborted for hand in hands),
            "learning_rate": rate,
            **stats,
            **losses,
            **self._settle(name, exploiter, hands, owners, end - start),
        }
        if self.progress.iteration % self.cfg.storage.quick_eval_every == 0:
            record |= {f"greedy_{k}": v for k, v in self.quick_eval().items()}
        return record

    def _learn(
        self, actor: Actor, critic: Critic, optimizer: torch.optim.Optimizer, batch: ppo.Batch, rate: float
    ) -> dict[str, float]:
        """整輪都因連莊過多而作廢時，沒有資料可更新。"""
        for group in optimizer.param_groups:
            group["lr"] = rate
        if not len(batch):
            return {}
        return ppo.update(actor, critic, optimizer, batch, self.cfg.ppo, self.compute, self.rng)

    def _settle(
        self, name: str | None, exploiter: Exploiter | None, hands: list, owners: np.ndarray, seconds: float
    ) -> dict[str, float | int | str]:
        """記下這輪對舊版本與 exploiter 的成績；exploiter 時間到就存進對手池並重新複製。"""
        record: dict[str, float | int | str] = {}
        if name:
            count, main, _ = pool.score(hands, owners, OLD)
            if count:
                self.records = pool.add(self.records, name, count, main / count)
                record |= {"opponent": name, "opponent_hands": count, "opponent_points": main / count}
        if exploiter:
            count, _, side = pool.score(hands, owners, EXPLOITER)
            exploiter.lineage = exploiter.lineage.played(seconds, count, side)
            record |= {
                "exploiter_generation": exploiter.lineage.generation,
                "exploiter_hours": exploiter.lineage.seconds / 3600,
                "exploiter_hands": count,
            }
            if count:
                record["exploiter_points"] = side / count
            if exploiter.due():
                exploiter.retire((self.actor, self.critic))
        self._write_pool()
        return record

    def quick_eval(self) -> dict[str, float]:
        choose = chooser(self.actor, self.compute, greedy=True)
        deals = self.cfg.storage.quick_eval_deals
        return duel.report(duel.play(choose, duel.greedy, QUICK_EVAL_SEED, deals, self.threads))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cpu", type=int, required=True, help="CPU 用量上限（百分比）")
    parser.add_argument("--gpu", type=int, required=True, help="顯示卡用量上限（百分比）")
    parser.add_argument("--run", type=Path, default=storage.RUN)
    parser.add_argument("--config", type=Path, default=configuration.DEFAULT)
    parser.add_argument("--iterations", type=int, default=0, help="0 表示一直訓練")
    args = parser.parse_args()
    threads = limits.limit(args.cpu, idle=True)
    torch.set_num_threads(threads)
    compute = pick(args.gpu)
    trainer = Trainer(configuration.load(args.config), args.run, compute, threads)
    print(f"使用 {compute.device}、{threads} 執行緒，已完成 {trainer.progress.iteration} 輪", flush=True)
    done = 0
    while not args.iterations or done < args.iterations:
        record = trainer.iterate()
        trainer.save()
        storage.append(args.run / "metrics.jsonl", {"time": time.time(), **record})
        shown = {k: float(f"{v:.4g}") if isinstance(v, float) else v for k, v in record.items()}
        print(shown, flush=True)
        done += 1


if __name__ == "__main__":
    main()
