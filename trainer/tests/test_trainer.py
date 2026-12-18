"""訓練程式。需要先執行 python build_env.py。"""

import json
import time
from dataclasses import replace
from datetime import datetime
from pathlib import Path

import mahjong_env as env
import numpy as np
import pytest
import torch

from mahjong_rl import config, duel, examiners, ppo, storage
from mahjong_rl.compute import Compute, Rest, rest_seconds
from mahjong_rl.evaluate import pending
from mahjong_rl.live import Broadcast
from mahjong_rl.model import Actor, Critic
from mahjong_rl.rollout import Hand, Step, assign_old_seats, chooser, play
from mahjong_rl.serve import answer
from mahjong_rl.supervise import wanted
from mahjong_rl.train import Progress, Trainer, advance

CPU = Compute(torch.device("cpu"))
CFG = config.load()
SMALL = replace(
    CFG,
    model=config.Model(16, 1),
    selfplay=replace(CFG.selfplay, practice_tables=12, match_tables=3, old_table_rate=1.0),
    ppo=replace(CFG.ppo, minibatch=64),
    storage=replace(CFG.storage, snapshot_minutes=0, quick_eval_every=2, quick_eval_deals=3),
)


def step(tables, seats, learner, hands=()):
    zeros = np.zeros(len(tables))
    return Step(np.array(tables), np.array(seats), np.array(learner), {}, zeros, zeros, tuple(hands))


def hand(table, payments):
    return Hand(table, 0, 0, 1, 0, 1, 0, False, payments)


def test_points_are_credited_to_each_seats_last_decision():
    steps = [
        step([0, 1], [0, 2], [True, True]),
        step([0, 1], [1, 2], [True, True], [hand(1, (0, 0, 90, -90))]),
        step([0], [0], [True], [hand(0, (60, -60, 0, 0))]),
    ]
    values = np.array([1, 2, 3, 4, 5], np.float32)
    got = ppo.advantages(steps, values, 2, 30.0, 0.5)
    last0, last1, seat1 = 2 - 5, 3 - 4, -2 - 3
    np.testing.assert_allclose(got, [5 - 1 + 0.5 * last0, 4 - 2 + 0.5 * last1, seat1, last1, last0])


def test_old_version_rows_are_skipped():
    steps = [
        step([0], [0], [True]),
        step([0], [1], [False]),
        step([0], [0], [True], [hand(0, (30, -30, 0, 0))]),
    ]
    got = ppo.advantages(steps, np.zeros(2, np.float32), 1, 30.0, 1.0)
    np.testing.assert_allclose(got, [1, 1])


def test_aborted_matches_are_dropped():
    steps = play(env.Tables([1, 2], True, 1), chooser(Actor(16, 1), CPU), None, np.zeros((2, 4), bool))
    total = sum(len(s.actions) for s in steps)
    bad = sum((s.tables == 0).sum() for s in steps)
    spoiled = [
        replace(s, hands=tuple(replace(h, aborted=h.table == 0) for h in s.hands)) for s in steps
    ]
    batch = ppo.make_batch(spoiled, 2, Critic(16, 1), CFG.ppo, CPU)
    assert 0 < len(batch) == total - bad
    assert len(batch.observed["planes"]) == len(batch.returns) == len(batch)


def test_seat_assignment():
    counts = assign_old_seats(np.random.default_rng(0), 1000, 0.2, 2).sum(1)
    assert set(counts) == {0, 2}
    assert 0.15 < (counts == 2).mean() < 0.25


def test_illegal_actions_have_no_probability():
    tables = env.Tables(list(range(8)), True, 1)
    seen = tables.observe(False)
    inputs = [torch.from_numpy(seen[k]) for k in ("planes", "scalars", "mask")]
    probs = Actor(16, 1)(*inputs).exp()
    assert probs[~inputs[2]].max() < 1e-6
    torch.testing.assert_close(probs.sum(1), torch.ones(8))
    with pytest.raises(ValueError):
        tables.step(np.full(8, 74))


def test_train_saves_and_resumes(tmp_path: Path):
    trainer = Trainer(SMALL, tmp_path, CPU, 1)
    for _ in range(2):
        record = trainer.iterate()
        trainer.save()
    assert record["decisions"] > 0 and "greedy_points" in record
    assert record["learning_rate"] == ppo.learning_rate(SMALL.ppo, trainer.progress.hands - record["hands"])
    assert len(storage.snapshots(tmp_path)) == 2
    again = Trainer(SMALL, tmp_path, CPU, 1)
    assert again.progress == trainer.progress
    for a, b in zip(again.actor.parameters(), trainer.actor.parameters()):
        torch.testing.assert_close(a, b)


def test_fully_aborted_iteration_is_survivable(tmp_path: Path):
    # 沒學過的網路打整將，幾乎必定全部中止
    trainer = Trainer(SMALL, tmp_path, CPU, 1)
    trainer.progress = Progress(stage="match")
    record = trainer.iterate()
    assert (record["stage"], record["aborted_matches"], record["decisions"]) == ("match", 3, 0)


def test_stage_switches_once_draws_are_rare():
    stats = {"draw_rate": 0.1, "hands": 10}
    progress = Progress()
    for _ in range(CFG.selfplay.switch_window - 1):
        progress = advance(progress, stats, 1, 1.0, CFG)
        assert progress.stage == "practice"
    progress = advance(progress, stats, 1, 1.0, CFG)
    assert progress.stage == "match"
    assert advance(progress, {**stats, "draw_rate": 1.0}, 1, 1.0, CFG).stage == "match"


@pytest.mark.parametrize("name", [*examiners.NAMES, "greedy"])
def test_examiners_only_play_legal_moves(name):
    try:
        opponent = duel.greedy if name == "greedy" else examiners.load(name, CFG.examiners.project)
    except FileNotFoundError as error:
        pytest.skip(str(error))
    result = duel.play(chooser(Actor(16, 1), CPU), opponent, 5, 10, 1)
    # 沒學過的 AI 應該明顯輸
    assert duel.report(result)["points"] < 0


def test_same_deal_for_every_seat():
    planes = env.Tables([9] * 4, True, 1).observe(False)["planes"]
    assert (planes == planes[:1]).all()


def test_schedule():
    cfg = CFG.schedule
    assert wanted(datetime(2026, 12, 17, 12), False, cfg) == {"train": ("--cpu", "30", "--gpu", "80")}
    for full in ((17, 7, 59), (17, 17, 0), (19, 12, 0)):
        now = datetime(2026, 12, *full)
        assert set(wanted(now, False, cfg)) == {"train", "evaluate"}
        assert wanted(now, True, cfg) == {}
    assert rest_seconds(0.8, 80) == pytest.approx(0.2)


def test_short_rests_add_up_without_oversleeping():
    rest, start = Rest(), time.perf_counter()
    for _ in range(100):
        rest.add(0.002)
    # 逐次睡會花 1.5 秒以上；最多只該多睡一次的誤差
    assert 0.15 < time.perf_counter() - start < 0.3


def test_pending_prefers_new_versions(tmp_path: Path):
    for name in ("0000001", "0000002"):
        storage.save(tmp_path / "snapshots" / f"{name}.pt", {})
    done = [{"snapshot": "0000002", "examiner": "efficiency"}]
    jobs = [(path.stem, name) for path, name in pending(tmp_path, done)]
    assert jobs == [("0000002", "winrate"), ("0000001", "efficiency"), ("0000001", "winrate")]


def test_learning_rate_eases_down_by_hands_played():
    settings = replace(CFG.ppo, learning_rate=4e-4, final_learning_rate=1e-4, decay_start_hands=100, decay_end_hands=300)
    rate = lambda hands: ppo.learning_rate(settings, hands)
    assert rate(0) == rate(100) == 4e-4
    assert rate(300) == rate(10**9) == 1e-4
    assert rate(200) == pytest.approx(2.5e-4)
    rates = [rate(h) for h in range(100, 301, 10)]
    assert rates == sorted(rates, reverse=True)
    assert rate(110) > 3.95e-4, "前期幾乎不降"


def test_config_rejects_mistakes():
    text = config.DEFAULT.read_text(encoding="utf-8")
    for old, new in (
        ("clip =", "clipp ="),
        ("light_gpu_percent = 80", "light_gpu_percent = 0"),
        ("final_learning_rate = 3e-5", "final_learning_rate = 3e-3"),
        ("decay_end_hands = 500_000_000", "decay_end_hands = 1"),
    ):
        assert old in text
        with pytest.raises(ValueError):
            config.parse(text.replace(old, new))


def test_live_tables_are_written_only_when_watched(tmp_path):
    tables = env.Tables([1, 2], False, 1)
    live = Broadcast(tmp_path, 7, "match", np.zeros((2, 4), bool))
    live.update(tables)
    assert not (tmp_path / "live.json").exists()
    (tmp_path / "WATCHING").touch()
    tables.step(tables.greedy_actions())
    live.next_at = 0.0
    live.update(tables)
    data = json.loads((tmp_path / "live.json").read_text("utf-8"))
    assert (data["iteration"], data["phase"], len(data["tables"])) == (7, "play", 2)
    done, *_, actions, previous = data["tables"][0]
    assert (done, len(actions), previous) == (False, 1, None)
    while len(tables):
        tables.step(tables.greedy_actions())
    live.finish(tables)
    data = json.loads((tmp_path / "live.json").read_text("utf-8"))
    assert data["phase"] == "learn" and all(table[0] for table in data["tables"])


def test_playground_gets_a_legal_move_or_the_reason(tmp_path):
    actor = Actor(**vars(SMALL.model))
    saved = {"model": vars(SMALL.model), "actor": actor.state_dict()}
    storage.save(tmp_path / "snapshots" / "0000001.pt", saved)
    observed = env.Tables([3], True, 1).observe(False)
    request = {"version": "0000001", **{k: observed[k][0].tolist() for k in ("planes", "scalars", "mask")}}
    assert request["mask"][answer(tmp_path, request)["action"]]
    for bad in ({**request, "version": "0000002"}, {**request, "version": "../x"}, {}):
        assert "error" in answer(tmp_path, bad)


def test_playground_gets_every_legal_choice_with_its_probability(tmp_path):
    actor = Actor(**vars(SMALL.model))
    storage.save(tmp_path / "snapshots" / "0000001.pt", {"model": vars(SMALL.model), "actor": actor.state_dict()})
    observed = env.Tables([5], True, 1).observe(False)
    request = {"version": "0000001", **{k: observed[k][0].tolist() for k in ("planes", "scalars", "mask")}}
    reply = answer(tmp_path, request)
    options = reply["options"]
    legal = [i for i, ok in enumerate(request["mask"]) if ok]
    assert sorted(o["action"] for o in options) == legal
    assert abs(sum(o["probability"] for o in options) - 1) < 1e-5
    assert [o["probability"] for o in options] == sorted((o["probability"] for o in options), reverse=True)
    assert reply["action"] == options[0]["action"]
