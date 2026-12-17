"""依時段啟動與停止訓練、評測。暫停時完全結束子程式，釋放 CPU 與顯示卡。

中斷時最多損失正在進行的那一輪；之後從上一個存檔接續。
"""

from __future__ import annotations

import msvcrt
import subprocess
import sys
import time
from dataclasses import dataclass, replace
from datetime import datetime
from pathlib import Path
from typing import IO

from . import config as configuration
from . import limits, storage
from .config import Schedule

PAUSE = storage.RUN / "PAUSE"
CHECK_SECONDS = 2
RETRY_SECONDS = 60
MAX_FAILURES = 5
STABLE_SECONDS = 1800  # 執行這麼久後才出錯，就重新計算失敗次數

Command = tuple[str, ...]


def is_light(now: datetime, schedule: Schedule) -> bool:
    working = schedule.light_start <= now.hour < schedule.light_end
    return now.weekday() in schedule.light_days and working


def wanted(now: datetime, paused: bool, schedule: Schedule) -> dict[str, Command]:
    """此刻應該執行的程式與參數。"""
    if paused:
        return {}
    if is_light(now, schedule):
        cpu, gpu = schedule.light_cpu_percent, schedule.light_gpu_percent
        return {"train": ("--cpu", str(cpu), "--gpu", str(gpu))}
    cpu, gpu = schedule.full_cpu_percent, schedule.full_gpu_percent
    jobs: dict[str, Command] = {"train": ("--cpu", str(cpu), "--gpu", str(gpu))}
    if cpu < 100:
        jobs["evaluate"] = ("--cpu", str(100 - cpu))
    return jobs


@dataclass(frozen=True)
class Job:
    command: Command
    process: subprocess.Popen | None
    started: float
    failures: int = 0


def say(message: str) -> None:
    print(f"{datetime.now():%m-%d %H:%M:%S} {message}", flush=True)


def launch(name: str, command: Command, failures: int = 0) -> Job:
    log = storage.RUN / f"{name}.log"
    with log.open("a", encoding="utf-8") as output:
        process = subprocess.Popen(
            [sys.executable, "-X", "utf8", "-m", f"mahjong_rl.{name}", *command],
            cwd=configuration.ROOT / "trainer",
            stdout=output,
            stderr=subprocess.STDOUT,
        )
    say(f"啟動 {name} {' '.join(command)}")
    return Job(command, process, time.monotonic(), failures)


def stop(name: str, job: Job) -> None:
    """連同它開的子程式一起結束。"""
    if job.process and job.process.poll() is None:
        kill = ["taskkill", "/T", "/F", "/PID", str(job.process.pid)]
        subprocess.run(kill, stdout=subprocess.DEVNULL, check=False)
        job.process.wait()
        say(f"停止 {name}")


def check(name: str, job: Job) -> Job:
    """程式意外結束時，隔一段時間重試；連續失敗太多次就報錯。"""
    if job.process is None:
        ready = time.monotonic() - job.started >= RETRY_SECONDS
        return launch(name, job.command, job.failures) if ready else job
    if job.process.poll() is None:
        return job
    stable = time.monotonic() - job.started >= STABLE_SECONDS
    failures = 1 if stable else job.failures + 1
    say(f"{name} 意外結束（代碼 {job.process.returncode}），原因見 {storage.RUN / name}.log")
    if failures >= MAX_FAILURES:
        raise RuntimeError(f"{name} 連續失敗 {failures} 次，停止重試")
    return replace(job, process=None, started=time.monotonic(), failures=failures)


def single_instance(path: Path) -> IO[str]:
    """避免同時開兩個訓練；回傳的檔案要保持開啟。"""
    path.parent.mkdir(parents=True, exist_ok=True)
    file = path.open("a")
    try:
        msvcrt.locking(file.fileno(), msvcrt.LK_NBLCK, 1)
    except OSError as error:
        file.close()
        raise SystemExit("訓練已經在執行，不需要再開一次。") from error
    return file


def refresh(jobs: dict[str, Job], plan: dict[str, Command]) -> dict[str, Job]:
    """讓執行中的程式與計畫一致。"""
    kept = {name: job for name, job in jobs.items() if plan.get(name) == job.command}
    for name in jobs.keys() - kept.keys():
        stop(name, jobs[name])
    return {
        name: check(name, kept[name]) if name in kept else launch(name, command)
        for name, command in plan.items()
    }


def main() -> None:
    schedule = configuration.load().schedule
    jobs: dict[str, Job] = {}
    with single_instance(storage.RUN / "supervise.lock"):
        say("開始排程。雙擊 pause.cmd 暫停、resume.cmd 繼續，在這個視窗按 Ctrl+C 結束。")
        was_paused = False
        try:
            while True:
                paused = PAUSE.exists()
                if paused != was_paused:
                    say("已暫停" if paused else "繼續")
                was_paused = paused
                jobs = refresh(jobs, wanted(datetime.now(), paused, schedule))
                limits.keep_awake(bool(jobs))
                time.sleep(CHECK_SECONDS)
        except KeyboardInterrupt:
            say("結束")
        finally:
            for name, job in jobs.items():
                stop(name, job)


if __name__ == "__main__":
    main()
