"""存檔與紀錄。寫入時先寫暫存檔再取代，中途被關掉也不會壞檔。"""

from __future__ import annotations

import json
import os
from pathlib import Path
from typing import Any

import torch

from .config import ROOT

RUN = ROOT / "runs" / "main"


def save(path: Path, data: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    temporary = path.with_suffix(".tmp")
    torch.save(data, temporary)
    os.replace(temporary, path)


def load(path: Path, device: torch.device) -> dict[str, Any]:
    return torch.load(path, map_location=device, weights_only=True)


def snapshots(run: Path) -> list[Path]:
    """歷史版本，由舊到新。"""
    return sorted((run / "snapshots").glob("*.pt"))


def append(path: Path, record: dict[str, Any]) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("a", encoding="utf-8") as file:
        file.write(json.dumps(record, ensure_ascii=False) + "\n")


def read(path: Path) -> list[dict[str, Any]]:
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line]
