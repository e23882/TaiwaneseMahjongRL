"""AI 怎麼判斷別家聽牌：
1. 讓 AI 四家自我對打，記下出牌局面與 oracle 給的「各家是否聽牌」（AI 出牌時看不到）。
2. 用 AI 內部特徵（256 維）訓練線性探針，看能否讀出各家是否聽牌；另以簡單規則當對照。
3. 把某家的某種線索換成別的局面的（打亂），看探針準確度與 AI 的防守變差多少。

用法（在專案根目錄）：
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\probe_tenpai.py collect --out 資料夾
  trainer\\.venv\\Scripts\\python.exe -X utf8 tools\\probe_tenpai.py probe --out 資料夾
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
import torch.nn.functional as F  # noqa: E402

from mahjong_rl import limits, storage  # noqa: E402
from mahjong_rl.model import Actor  # noqa: E402

KINDS, SEAT_BASE, SEAT_PLANES = 34, 16, 6
FIRST_SEED = 5_000_000_000
CHUNK = 50
KEEP = 0.5
OPPONENTS = ("下家", "對家", "上家")


def load_actor(model: str) -> Actor:
    saved = storage.load(Path(model), torch.device("cpu"))
    actor = Actor(**saved["model"])
    actor.load_state_dict(saved["actor"])
    return actor.eval()


def play_chunk(model: str, seed: int, deals: int) -> dict[str, np.ndarray]:
    torch.set_num_threads(1)
    actor = load_actor(model)
    rng = np.random.default_rng(seed)
    tables = env.Tables([seed + d for d in range(deals)], True, 1)
    parts: dict[str, list[np.ndarray]] = {k: [] for k in ("planes", "scalars", "mask", "tenpai", "danger", "game")}
    while len(tables):
        index, _ = tables.actors()
        observed = tables.observe(True)
        with torch.no_grad():
            inputs = [torch.from_numpy(observed[k]) for k in ("planes", "scalars", "mask")]
            actions = actor(*inputs).argmax(1).numpy()
        turn = (observed["scalars"][:, 24] == 0) & (actions < KINDS) & (rng.random(len(index)) < KEEP)
        if turn.any():
            p, o = observed["planes"][turn], observed["oracle_planes"][turn]
            waits = np.stack([o[:, k * 6 + 4] > 0 for k in range(3)], 1)
            passed = np.stack([p[:, SEAT_BASE + (k + 1) * SEAT_PLANES + 5] > 0 for k in range(3)], 1)
            parts["planes"].append(p)
            parts["scalars"].append(observed["scalars"][turn])
            parts["mask"].append(observed["mask"][turn])
            parts["tenpai"].append(waits.any(2))
            parts["danger"].append(waits & ~passed)
            parts["game"].append(seed + index[turn])
        tables.step(actions)
    return {k: np.concatenate(v) for k, v in parts.items()}


def collect(args: argparse.Namespace) -> None:
    model = str(storage.snapshots(storage.RUN)[-1])
    args.out.mkdir(parents=True, exist_ok=True)
    with ProcessPoolExecutor(limits.limit(args.cpu, idle=True)) as pool:
        jobs = [pool.submit(play_chunk, model, FIRST_SEED + s, min(CHUNK, args.deals - s))
                for s in range(0, args.deals, CHUNK)]
        results = [job.result() for job in jobs]
    data = {k: np.concatenate([r[k] for r in results]) for k in results[0]}
    np.savez_compressed(args.out / "probe.npz", **data)
    (args.out / "probe_meta.json").write_text(json.dumps({"model": model}), encoding="utf-8")
    print(f"{len(data['game'])} 個出牌局面，聽牌比例 {data['tenpai'].mean(0).round(3).tolist()}（模型 {Path(model).stem}）")


@torch.no_grad()
def forward(actor: Actor, planes: np.ndarray, scalars: np.ndarray, mask: np.ndarray) -> tuple[np.ndarray, np.ndarray]:
    """回傳 AI 內部特徵與出牌機率。"""
    feats, probs = [], []
    for i in range(0, len(planes), 2048):
        pl, sc, ma = (torch.from_numpy(x[i:i + 2048]) for x in (planes, scalars, mask))
        h = actor.body(pl, sc)
        pooled = torch.cat([h.mean(2), h.amax(2)], 1)
        logits = torch.cat([actor.tiles(h).flatten(1), actor.others(pooled)], 1).float()
        feats.append(pooled.numpy())
        probs.append(F.softmax(logits.masked_fill(~ma, -1e9), 1)[:, :KINDS].numpy())
    return np.concatenate(feats), np.concatenate(probs)


def auc(score: np.ndarray, label: np.ndarray) -> float:
    order = score.argsort()
    ranks = np.empty(len(score))
    ranks[order] = np.arange(1, len(score) + 1)
    pos = label.sum()
    neg = len(label) - pos
    return float((ranks[label].sum() - pos * (pos + 1) / 2) / (pos * neg)) if pos and neg else float("nan")


class Probe:
    """標準化後的邏輯斯迴歸。"""

    def __init__(self, x: np.ndarray, y: np.ndarray, steps: int = 400) -> None:
        self.mean, self.std = x.mean(0), x.std(0) + 1e-6
        xt = torch.from_numpy((x - self.mean) / self.std).float()
        yt = torch.from_numpy(y.astype(np.float32))
        self.linear = torch.nn.Linear(x.shape[1], 1)
        opt = torch.optim.Adam(self.linear.parameters(), lr=0.05, weight_decay=1e-4)
        for _ in range(steps):
            opt.zero_grad()
            F.binary_cross_entropy_with_logits(self.linear(xt).squeeze(1), yt).backward()
            opt.step()

    @torch.no_grad()
    def __call__(self, x: np.ndarray) -> np.ndarray:
        return self.linear(torch.from_numpy((x - self.mean) / self.std).float()).squeeze(1).numpy()


def cue_groups(k: int) -> dict[str, tuple[list[int], list[int]]]:
    """第 k 個對手（0 下家、1 對家、2 上家）的各種線索，以及全桌共用的線索：（平面編號、純量編號）。"""
    base = SEAT_BASE + (k + 1) * SEAT_PLANES
    return {
        "這家吃碰槓的次數": ([], [11 + k + 1]),
        "這家吃碰了哪些牌": ([base], []),
        "這家碰槓的是哪張牌": ([base + 1], []),
        "這家暗槓幾次": ([], [15 + k]),
        "這家打過哪些牌": ([base + 2], []),
        "這家被吃碰走的捨牌": ([base + 4], []),
        "這家的捨牌順序": ([base + 3], []),
        "這家的過水牌": ([base + 5], []),
        "這家的花牌": ([], [18 + k + 1]),
        "牌牆剩幾張": ([], [1]),
        "每種牌還剩幾張沒出現": ([8, 9, 10, 11], []),
        "莊家與連莊數": ([], [2, 3, 4, 5, 6]),
        "圈風與門風": ([6, 7], [7, 8, 9, 10]),
        "自己的手牌與向聽": ([0, 1, 2, 3, 12, 13, 14, 15], [0]),
    }


def simple_features(d: dict[str, np.ndarray], k: int) -> np.ndarray:
    base = SEAT_BASE + (k + 1) * SEAT_PLANES
    melds = d["scalars"][:, 11 + k + 1]
    discards = d["planes"][:, base + 2].astype(float).sum(1) / 25
    return np.stack([melds, discards, d["scalars"][:, 1], melds * d["scalars"][:, 1]], 1)


def shuffled(d: dict[str, np.ndarray], planes: list[int], scalars: list[int], rng) -> tuple[np.ndarray, np.ndarray]:
    order = rng.permutation(len(d["planes"]))
    p, s = d["planes"].copy(), d["scalars"].copy()
    if planes:
        p[:, planes] = d["planes"][order][:, planes]
    if scalars:
        s[:, scalars] = d["scalars"][order][:, scalars]
    return p, s


def danger_mass(probs: np.ndarray, danger: np.ndarray, tenpai: np.ndarray) -> float:
    """這家聽牌時，AI 打出會讓他胡的牌的機率。"""
    return float((probs * danger).sum(1)[tenpai].mean())


def probe(args: argparse.Namespace) -> None:
    torch.set_num_threads(limits.limit(args.cpu, idle=True))
    raw = dict(np.load(args.out / "probe.npz"))
    meta = json.loads((args.out / "probe_meta.json").read_text(encoding="utf-8"))
    actor = load_actor(meta["model"])
    rng = np.random.default_rng(0)
    test_games = np.unique(raw["game"])
    test_games = set(rng.choice(test_games, len(test_games) // 4, replace=False).tolist())
    is_test = np.array([g in test_games for g in raw["game"]])
    train = {k: v[~is_test] for k, v in raw.items()}
    test = {k: v[is_test] for k, v in raw.items()}
    feats_train, _ = forward(actor, train["planes"], train["scalars"], train["mask"])
    feats_test, probs_test = forward(actor, test["planes"], test["scalars"], test["mask"])
    result: dict = {"model": Path(meta["model"]).stem, "train": int(len(feats_train)), "test": int(len(feats_test))}
    probes = []
    for k, name in enumerate(OPPONENTS):
        y_train, y_test = train["tenpai"][:, k], test["tenpai"][:, k]
        inner = Probe(feats_train, y_train)
        simple = Probe(simple_features(train, k), y_train)
        probes.append(inner)
        score = inner(feats_test)
        melds = np.rint(test["scalars"][:, 11 + k + 1] * 5)
        left = np.rint(test["scalars"][:, 1] * 64)
        result[name] = {
            "聽牌比例": round(float(y_test.mean()), 3),
            "AI 內部判斷 AUC": round(auc(score, y_test), 3),
            "簡單規則 AUC": round(auc(simple(simple_features(test, k)), y_test), 3),
            "依吃碰次數": {f"{m} 次": round(auc(score[melds == m], y_test[melds == m]), 3)
                      for m in range(0, 5) if (melds == m).sum() > 300},
            "依牌牆剩餘": {label: round(auc(score[(left >= lo) & (left <= hi)], y_test[(left >= lo) & (left <= hi)]), 3)
                      for label, lo, hi in (("40 張以上", 40, 99), ("20～39 張", 20, 39), ("19 張以下", 0, 19))},
            "這家聽牌時 AI 打危險牌機率": round(danger_mass(probs_test, test["danger"][:, k], y_test), 4),
        }
    importance: dict[str, dict] = {}
    for group in cue_groups(0):
        rows = {}
        for k, name in enumerate(OPPONENTS):
            planes, scalars = cue_groups(k)[group]
            p, s = shuffled(test, planes, scalars, rng)
            feats, probs = forward(actor, p, s, test["mask"])
            y = test["tenpai"][:, k]
            rows[name] = {
                "AUC": round(auc(probes[k](feats), y), 3),
                "危險牌機率": round(danger_mass(probs, test["danger"][:, k], y), 4),
            }
        importance[group] = rows
        print(group, rows, flush=True)
    result["打亂線索後"] = importance
    (args.out / "probe_result.json").write_text(json.dumps(result, ensure_ascii=False, indent=1), encoding="utf-8")
    print(json.dumps(result, ensure_ascii=False, indent=1))


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=("collect", "probe"))
    parser.add_argument("--out", type=Path, required=True)
    parser.add_argument("--deals", type=int, default=2000)
    parser.add_argument("--cpu", type=int, default=25)
    args = parser.parse_args()
    collect(args) if args.command == "collect" else probe(args)


if __name__ == "__main__":
    main()
