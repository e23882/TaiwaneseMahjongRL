"""運算裝置，以及限制顯示卡用量。"""

from __future__ import annotations

import time
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass, field

import torch


# Windows 一次至少睡約 16 毫秒；每段運算只有幾毫秒，逐次休息會睡過頭，要累積到夠長才睡
SHORTEST_REST = 0.03


class Rest:
    """累積該休息的時間，夠長才休息一次，並扣掉實際睡掉的時間。"""

    def __init__(self) -> None:
        self.owed = 0.0

    def add(self, seconds: float) -> None:
        self.owed += seconds
        if self.owed >= SHORTEST_REST:
            start = time.perf_counter()
            time.sleep(self.owed)
            self.owed -= time.perf_counter() - start


@dataclass(frozen=True)
class Compute:
    device: torch.device
    gpu_percent: int = 100
    rest: Rest = field(default_factory=Rest, compare=False)

    @contextmanager
    def busy(self) -> Iterator[None]:
        """包住一小段運算；之後依比例休息，讓顯示卡有空檔處理畫面。

        顯示卡上用半精度加速，CPU 維持原精度。
        """
        on_gpu = self.device.type == "cuda"
        start = time.perf_counter()
        with torch.autocast(self.device.type, torch.bfloat16, enabled=on_gpu):
            yield
        if on_gpu and self.gpu_percent < 100:
            torch.cuda.synchronize(self.device)
            self.rest.add(rest_seconds(time.perf_counter() - start, self.gpu_percent))


def rest_seconds(busy: float, percent: int) -> float:
    """忙碌 busy 秒後，要休息多久才能讓用量等於 percent。"""
    return busy * (100 - percent) / percent


def pick(gpu_percent: int) -> Compute:
    if not torch.cuda.is_available():
        return Compute(torch.device("cpu"))
    device = torch.device("cuda", 0)
    torch.cuda.set_per_process_memory_fraction(gpu_percent / 100, device)
    return Compute(device, gpu_percent)
