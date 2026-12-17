"""限制 CPU 用量，讓電腦同時還能正常工作。"""

from __future__ import annotations

import ctypes
import os

BELOW_NORMAL, IDLE = 0x4000, 0x40
ES_CONTINUOUS, ES_SYSTEM_REQUIRED = 0x80000000, 0x1


def threads(percent: int) -> int:
    """該比例對應的邏輯處理器數，無條件捨去但至少 1。"""
    return max(1, (os.cpu_count() or 1) * percent // 100)


def limit(percent: int, idle: bool) -> int:
    """限制本程式與子程式可用的處理器並降低優先權，回傳可用數量。

    從編號最後的處理器開始用；在 i7-13700 上是效率核心。
    """
    count, total = threads(percent), os.cpu_count() or 1
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetCurrentProcess.restype = ctypes.c_void_p
    kernel.SetProcessAffinityMask.argtypes = (ctypes.c_void_p, ctypes.c_size_t)
    kernel.SetPriorityClass.argtypes = (ctypes.c_void_p, ctypes.c_uint32)
    process = kernel.GetCurrentProcess()
    mask = sum(1 << core for core in range(total - count, total))
    if not kernel.SetProcessAffinityMask(process, mask):
        raise ctypes.WinError(ctypes.get_last_error())
    if not kernel.SetPriorityClass(process, IDLE if idle else BELOW_NORMAL):
        raise ctypes.WinError(ctypes.get_last_error())
    return count


def keep_awake(active: bool) -> None:
    """執行期間避免電腦自動睡眠；不改系統設定，程式結束就失效。"""
    flags = ES_CONTINUOUS | (ES_SYSTEM_REQUIRED if active else 0)
    ctypes.windll.kernel32.SetThreadExecutionState(ctypes.c_uint(flags))
