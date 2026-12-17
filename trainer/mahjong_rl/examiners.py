"""把 TaiwanMahjongAI 的 efficiency 與 winrate 接成考官。它們不參與訓練。

考官不懂台數，也不知道吃碰後有不能打的牌；遇到不合法的選擇時，改用它的下一個選擇。
"""

from __future__ import annotations

import sys

import numpy as np

from .config import ROOT
from .duel import Opponent

KAN, CHI, PON, OPEN_KAN, WIN, PASS = 34, 68, 71, 72, 73, 74
NAMES = ("efficiency", "winrate")


def load(name: str, project: str) -> Opponent:
    source = (ROOT / project / "src").resolve()
    if not source.is_dir():
        raise FileNotFoundError(f"找不到考官專案：{source}，請檢查 config.toml 的 [examiners]")
    if str(source) not in sys.path:
        sys.path.insert(0, str(source))
    from taiwan_mahjong.hand import rank_discards
    from taiwan_mahjong.policy.efficiency import EfficiencyPolicy
    from taiwan_mahjong.policy.winrate import WinRatePolicy
    from taiwan_mahjong.state import Claim, ClaimKind, Discard, Meld, MeldKind, Observation

    policies = {"efficiency": EfficiencyPolicy, "winrate": WinRatePolicy}
    if name not in policies:
        raise ValueError(f"不認得的考官：{name}")
    policy = policies[name]()
    kinds = {
        "Chi": MeldKind.CHI,
        "Pon": MeldKind.PON,
        "OpenKan": MeldKind.KAN,
        "AddedKan": MeldKind.KAN,
        "ConcealedKan": MeldKind.CONCEALED_KAN,
    }
    codes = {ClaimKind.PON: PON, ClaimKind.KAN: OPEN_KAN}

    def claim(tile: int, obs: Observation, legal: np.ndarray) -> int:
        options = [Claim(ClaimKind.CHI, tile, tile - i) for i in range(3) if legal[CHI + i]]
        options += [Claim(kind, tile, tile) for kind, code in codes.items() if legal[code]]
        chosen = policy.choose_claim(obs, tuple(options)) if options else None
        if chosen is None:
            return PASS
        return CHI + tile - chosen.start if chosen.kind is ClaimKind.CHI else codes[chosen.kind]

    def turn(obs: Observation, legal: np.ndarray) -> int:
        chosen = policy.choose_turn(obs)
        if chosen.kan and legal[KAN + chosen.tile]:
            return KAN + chosen.tile
        ranked = [] if chosen.kan else [chosen.tile]
        if name == "winrate":
            ranked += [choice.tile for choice in policy.rank(obs)]
        ranked += [option.tile for option in rank_discards(obs.hand, obs.open_melds, obs.left)]
        return next(tile for tile in ranked if legal[tile])

    def choose(seen: dict, legal: np.ndarray) -> int:
        if legal[WIN]:
            return WIN
        obs = Observation(
            tuple(seen["hand"]),
            tuple(tuple(Meld(kinds[k], t) for k, t in melds) for melds in seen["melds"]),
            tuple(Discard(*d) for d in seen["discards"]),
            seen["draws_left"],
        )
        return claim(seen["offered"], obs, legal) if seen["claiming"] else turn(obs, legal)

    return lambda tables, rows, mask: np.array(
        [choose(tables.describe(int(row)), legal) for row, legal in zip(rows, mask)], np.int64
    )
