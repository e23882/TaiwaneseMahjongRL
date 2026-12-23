"""AI 靠哪些資訊贏牌：AI 坐一家、三家 efficiency，每次把 AI 看到的某一類資訊換成同一批
其他牌桌的（打亂），量 AI 少贏多少點、胡牌率與放槍率怎麼變。每一類都用同一批牌。

用法（在專案根目錄）：
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\ablate_inputs.py --deals 2000 --out 資料夾
"""

from __future__ import annotations

import argparse
import json
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

TRAINER = Path(__file__).resolve().parents[1] / "trainer"
sys.path.insert(0, str(TRAINER))

import mahjong_env as env  # noqa: E402
import torch  # noqa: E402

from mahjong_rl import config as configuration  # noqa: E402
from mahjong_rl import duel, examiners, limits, storage  # noqa: E402
from mahjong_rl.compute import Compute  # noqa: E402
from mahjong_rl.model import Actor  # noqa: E402
from mahjong_rl.rollout import chooser  # noqa: E402

FIRST_SEED = 6_000_000_000
CHUNK = 25
def others(*offsets: int) -> list[int]:
    return [16 + s * 6 + i for s in (1, 2, 3) for i in offsets]


# 名稱：（平面編號、純量編號）
GROUPS: dict[str, tuple[list[int], list[int]]] = {
    "不遮（基準）": ([], []),
    "自己的手牌": ([0, 1, 2, 3], []),
    "剛摸到／別家剛打出的牌": ([4, 5], []),
    "圈風與門風": ([6, 7], list(range(7, 11))),
    "每種牌還剩幾張沒出現": ([8, 9, 10, 11], []),
    "哪幾張捨牌能維持最低向聽、各有幾張進張": ([12, 13], []),
    "摸哪些牌會前進、聽哪些牌": ([14, 15], []),
    "自己的向聽數": ([], [0]),
    "牌牆剩幾張": ([], [1]),
    "莊家與連莊數": ([], [2, 3, 4, 5, 6]),
    "自己的吃碰與捨牌": ([16, 17, 18, 19, 20, 21], [11]),
    "別家的吃碰槓": (others(0, 1), [12, 13, 14, 15, 16, 17]),
    "別家打過哪些牌（含被吃碰的）": (others(2, 4), []),
    "別家的捨牌順序": (others(3), []),
    "別家的過水牌": (others(5), []),
    "花牌": ([], list(range(18, 23))),
    "現在胡牌有幾台": ([], [26, 27]),
    "吃碰後向聽會不會前進": ([], list(range(28, 33))),
}


def masked_chooser(actor: Actor, planes: list[int], scalars: list[int], seed: int):
    base = chooser(actor, Compute(torch.device("cpu")), greedy=True)
    rng = np.random.default_rng(seed)

    def choose(observed: dict[str, np.ndarray]):
        if not planes and not scalars:
            return base(observed)
        order = rng.permutation(len(observed["planes"]))
        p, s = observed["planes"].copy(), observed["scalars"].copy()
        p[:, planes] = observed["planes"][order][:, planes]
        s[:, scalars] = observed["scalars"][order][:, scalars]
        return base({"planes": p, "scalars": s, "mask": observed["mask"]})

    return choose


def play_chunk(model: str, project: str, group: str, seed: int, deals: int) -> np.ndarray:
    torch.set_num_threads(1)
    saved = storage.load(Path(model), torch.device("cpu"))
    actor = Actor(**saved["model"])
    actor.load_state_dict(saved["actor"])
    planes, scalars = GROUPS[group]
    choose = masked_chooser(actor.eval(), planes, scalars, seed)
    return duel.play(choose, examiners.load("efficiency", project), seed, deals, 1)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--deals", type=int, default=2000)
    parser.add_argument("--cpu", type=int, default=25)
    parser.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    model = str(storage.snapshots(storage.RUN)[-1])
    project = configuration.load().examiners.project
    args.out.mkdir(parents=True, exist_ok=True)
    results = {"model": Path(model).stem, "deals": args.deals, "groups": {}}
    with ProcessPoolExecutor(limits.limit(args.cpu, idle=True)) as pool:
        for group in GROUPS:
            jobs = [pool.submit(play_chunk, model, project, group, FIRST_SEED + s, min(CHUNK, args.deals - s))
                    for s in range(0, args.deals, CHUNK)]
            result = np.concatenate([job.result() for job in jobs])
            np.save(args.out / f"{list(GROUPS).index(group):02d}.npy", result)
            results["groups"][group] = duel.report(result)
            print(group, {k: round(v, 4) for k, v in results["groups"][group].items()}, flush=True)
    (args.out / "ablate.json").write_text(json.dumps(results, ensure_ascii=False, indent=1), encoding="utf-8")


if __name__ == "__main__":
    main()
