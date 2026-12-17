"""出牌網路與評分網路。

出牌網路只看得到合法資訊；評分網路另外看得到別家手牌，只在訓練時用來判斷局面好壞。
"""

from __future__ import annotations

import mahjong_env as env
import torch
from torch import Tensor, nn
from torch.nn import functional as F

KINDS = 34
GROUPS = 8
# 萬、筒、索、字之間各空一格，卷積才不會把不同花色當成相鄰
POSITIONS = [t + min(t // 9, 3) for t in range(KINDS)]
LENGTH = KINDS + 3


class Block(nn.Module):
    """殘差區塊，並把整副牌的平均資訊加回每個位置。"""

    def __init__(self, channels: int) -> None:
        super().__init__()
        self.norm1 = nn.GroupNorm(GROUPS, channels)
        self.conv1 = nn.Conv1d(channels, channels, 3, padding=1, bias=False)
        self.norm2 = nn.GroupNorm(GROUPS, channels)
        self.conv2 = nn.Conv1d(channels, channels, 3, padding=1, bias=False)
        self.pool = nn.Linear(channels, channels)
        nn.init.zeros_(self.conv2.weight)

    def forward(self, x: Tensor) -> Tensor:
        y = self.conv1(F.relu(self.norm1(x)))
        y = y + self.pool(y.mean(2)).unsqueeze(2)
        return x + self.conv2(F.relu(self.norm2(y)))


class Body(nn.Module):
    def __init__(self, planes: int, scalars: int, channels: int, blocks: int) -> None:
        super().__init__()
        self.register_buffer("positions", torch.tensor(POSITIONS), persistent=False)
        self.stem = nn.Conv1d(planes, channels, 3, padding=1)
        self.scalars = nn.Linear(scalars, channels)
        self.blocks = nn.Sequential(*(Block(channels) for _ in range(blocks)))
        self.norm = nn.GroupNorm(GROUPS, channels)

    def forward(self, planes: Tensor, scalars: Tensor) -> Tensor:
        """planes 為 0–100 的 uint8；回傳 [批次, 通道, 34]。"""
        x = planes.to(scalars.dtype) / 100
        wide = x.new_zeros(x.shape[0], x.shape[1], LENGTH)
        wide[:, :, self.positions] = x
        h = self.stem(wide) + self.scalars(scalars).unsqueeze(2)
        return F.relu(self.norm(self.blocks(h)))[:, :, self.positions]


class Actor(nn.Module):
    def __init__(self, channels: int, blocks: int) -> None:
        super().__init__()
        self.body = Body(env.PLANES, env.SCALARS, channels, blocks)
        self.tiles = nn.Conv1d(channels, 2, 1)  # 打牌、槓
        self.others = nn.Linear(channels * 2, env.ACTIONS - 2 * KINDS)
        for head in (self.tiles, self.others):
            nn.init.zeros_(head.weight)
            nn.init.zeros_(head.bias)

    def forward(self, planes: Tensor, scalars: Tensor, mask: Tensor) -> Tensor:
        """回傳各動作的對數機率；不合法的動作為極小值。"""
        h = self.body(planes, scalars)
        pooled = torch.cat([h.mean(2), h.amax(2)], 1)
        logits = torch.cat([self.tiles(h).flatten(1), self.others(pooled)], 1).float()
        return F.log_softmax(logits.masked_fill(~mask, -1e9), 1)


class Critic(nn.Module):
    def __init__(self, channels: int, blocks: int) -> None:
        super().__init__()
        planes = env.PLANES + env.ORACLE_PLANES
        self.body = Body(planes, env.SCALARS + env.ORACLE_SCALARS, channels, blocks)
        self.value = nn.Sequential(
            nn.Linear(channels * 2, channels), nn.ReLU(), nn.Linear(channels, 1)
        )
        nn.init.zeros_(self.value[-1].weight)
        nn.init.zeros_(self.value[-1].bias)

    def forward(self, planes: Tensor, scalars: Tensor, o_planes: Tensor, o_scalars: Tensor) -> Tensor:
        h = self.body(torch.cat([planes, o_planes], 1), torch.cat([scalars, o_scalars], 1))
        return self.value(torch.cat([h.mean(2), h.amax(2)], 1)).float().squeeze(1)
