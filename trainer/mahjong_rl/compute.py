"""運算裝置，以及限制顯示卡用量。"""

from __future__ import annotations

import time
from collections.abc import Iterator
from contextlib import contextmanager
from dataclasses import dataclass

import torch


@dataclass(frozen=True)
class Compute:
    device: torch.device
    gpu_percent: int = 100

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
            time.sleep(rest_seconds(time.perf_counter() - start, self.gpu_percent))


def rest_seconds(busy: float, percent: int) -> float:
    """忙碌 busy 秒後，要休息多久才能讓用量等於 percent。"""
    return busy * (100 - percent) / percent


def pick(gpu_percent: int) -> Compute:
    if not torch.cuda.is_available():
        return Compute(torch.device("cpu"))
    device = torch.device("cuda", 0)
    torch.cuda.set_per_process_memory_fraction(gpu_percent / 100, device)
    return Compute(device, gpu_percent)
