"""訓練主程式。每一輪結束都存檔，可以隨時中斷再接續。"""

from __future__ import annotations

import argparse
import time
from dataclasses import asdict, dataclass, replace
from pathlib import Path

import mahjong_env as env
import numpy as np
import torch

from . import config as configuration
from . import duel, limits, ppo, storage
from .compute import Compute, pick
from .config import Config
from .live import Broadcast
from .model import Actor, Critic
from .rollout import Chooser, assign_old_seats, chooser, play, summarize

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
        self.optimizer = torch.optim.Adam(
            [*self.actor.parameters(), *self.critic.parameters()], cfg.ppo.learning_rate, eps=1e-5
        )
        self.rng = np.random.default_rng()
        self.progress = Progress()
        latest = run / "latest.pt"
        if latest.exists():
            self._restore(storage.load(latest, compute.device))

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

    def _old_player(self) -> Chooser | None:
        """隨機挑一個歷史版本；還沒有就回傳 None。"""
        files = storage.snapshots(self.run)
        if not files:
            return None
        saved = storage.load(files[self.rng.integers(len(files))], self.compute.device)
        actor = Actor(**saved["model"]).to(self.compute.device)
        actor.load_state_dict(saved["actor"])
        return chooser(actor.eval(), self.compute)

    def iterate(self) -> dict[str, float | int | str]:
        start = time.perf_counter()
        selfplay, stage = self.cfg.selfplay, self.progress.stage
        single = stage == "practice"
        count = selfplay.practice_tables if single else selfplay.match_tables
        old = self._old_player()
        rate = selfplay.old_table_rate if old else 0.0
        seats = assign_old_seats(self.rng, count, rate, selfplay.old_seats)
        tables = env.Tables(self.rng.integers(0, 2**63, count).tolist(), single, self.threads)
        live = Broadcast(self.run, self.progress.iteration + 1, stage, seats)
        steps = play(tables, chooser(self.actor, self.compute), old, seats, live.update)
        live.finish(tables)
        played = time.perf_counter()
        hands = [hand for step in steps for hand in step.hands]
        stats = summarize(hands)
        batch = ppo.make_batch(steps, count, self.critic, self.cfg.ppo, self.compute)
        del steps
        rate = ppo.learning_rate(self.cfg.ppo, self.progress.hands)
        for group in self.optimizer.param_groups:
            group["lr"] = rate
        losses = {}
        # 整輪都因連莊過多而作廢時，沒有資料可更新
        if len(batch):
            losses = ppo.update(
                self.actor, self.critic, self.optimizer, batch, self.cfg.ppo, self.compute, self.rng
            )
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
        }
        if self.progress.iteration % self.cfg.storage.quick_eval_every == 0:
            record |= {f"greedy_{k}": v for k, v in self.quick_eval().items()}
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
        shown = {k: round(v, 3) if isinstance(v, float) else v for k, v in record.items()}
        print(shown, flush=True)
        done += 1


if __name__ == "__main__":
    main()
