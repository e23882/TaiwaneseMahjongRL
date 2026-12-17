import {
  PLACES, PLAYERS, WINDS, drawResult, drawRiver, drawSeat, handTitle, isBlocked, node, pointsCell, request,
} from "/board.js";

const $ = (id) => document.getElementById(id);

/** 目前的畫面狀態；每次變更都換成新物件再重畫。 */
let state = { replay: null, step: 0, hands: [], lastFind: null };
let timer = null;
let loading = 0;

// ---- 小工具 ----

function notify(message) {
  $("notice").textContent = message;
  $("notice").hidden = !message;
}

/** 執行會連線的動作；失敗時顯示原因，過期的結果不套用。 */
async function run(task) {
  const ticket = ++loading;
  stop();
  try {
    const apply = await task();
    if (ticket === loading) apply();
  } catch (error) {
    if (ticket === loading) {
      notify(error instanceof TypeError ? "連不到伺服器，請確認 playground 還在執行。" : error.message);
    }
  }
}

// ---- 載入對局 ----

const replayPath = (id) => id.type === "rig"
  ? `/api/replay?rig=${id.what}&seed=${id.seed}`
  : `/api/replay?seed=${id.seed}&hand=${id.hand}`;

/** step 可以是步數，或由重播內容算出步數的函式。 */
function open(id, step = 0) {
  return run(async () => {
    const current = state.replay?.id;
    const sameMatch = id.type === "match" && current?.type === "match" && current.seed === id.seed;
    const [replay, hands] = await Promise.all([
      request(replayPath(id)),
      id.type === "rig" ? [] : sameMatch ? state.hands : request(`/api/match?seed=${id.seed}`),
    ]);
    return () => {
      notify(id.type === "rig" ? "這局的起手牌經過安排，不屬於任何一將，點數從 0 起算。" : "");
      state = { ...state, replay, hands };
      if (id.type === "match") $("seed").value = id.seed;
      drawLog();
      drawHands();
      goTo(typeof step === "function" ? step(replay) : step);
    };
  });
}

const firstSwapLimit = (replay) => replay.frames.findIndex((frame) => frame.seats.some(isBlocked));

/** 同一個牌型連按時，往後找下一局。 */
function find(what) {
  const from = state.lastFind?.what === what ? state.lastFind.seed + 1 : 0;
  $("find").disabled = true;
  return run(async () => {
    const found = await request(`/api/find?what=${what}&from=${from}`);
    return () => {
      state = { ...state, lastFind: { what, seed: found.seed } };
      open(found, what === "swap_limit" ? firstSwapLimit : Infinity);
    };
  }).finally(() => { $("find").disabled = false; });
}

function moveHand(change) {
  const id = state.replay?.id;
  if (id?.type !== "match") return;
  const hand = id.hand + change;
  if (hand >= 0 && hand < state.hands.length) open({ ...id, hand });
}

// ---- 播放 ----

const lastStep = () => state.replay.frames.length - 1;

function goTo(step) {
  if (!state.replay) return;
  state = { ...state, step: Math.max(0, Math.min(step, lastStep())) };
  if (state.step === lastStep()) stop();
  draw();
}

function stop() {
  clearInterval(timer);
  timer = null;
  $("play").textContent = "播放";
}

function togglePlay() {
  if (!state.replay) return;
  if (timer) return stop();
  if (state.step === lastStep()) goTo(0);
  timer = setInterval(() => goTo(state.step + 1), Number($("speed").value));
  $("play").textContent = "暫停";
}

// ---- 畫面 ----

function summaryText({ outcome, winner, payer, hand_tai: tai }) {
  const [who, other] = [PLAYERS[winner], PLAYERS[payer]];
  const how = {
    自摸: `${who}自摸`,
    放銃: `${who}胡，${other}放銃`,
    搶槓: `${who}搶${other}的槓`,
    七搶一: `${who}七搶一，${other}付`,
  }[outcome];
  return `${how}，${tai} 台`;
}

function draw() {
  const { replay, step } = state;
  const frame = replay.frames[step];
  const ended = step === lastStep();
  PLACES.forEach((place, seat) => {
    drawSeat(document.querySelector(`.seat[data-place=${place}]`), seat, frame, {
      hand: replay, result: ended ? replay.result : null,
    });
    drawRiver(document.querySelector(`.river[data-place=${place}]`), seat, frame);
  });
  $("info").replaceChildren(
    `${WINDS[replay.round_wind]}風圈`,
    node("b", { textContent: frame.draws_left }),
    "張可摸",
  );
  $("result").hidden = !ended;
  if (ended) drawResult($("result"), replay.result, replay);
  document.querySelectorAll("#log li").forEach((item, index) => {
    const button = item.firstChild;
    button.toggleAttribute("aria-current", index === step);
    if (index === step) button.scrollIntoView({ block: "nearest" });
  });
  $("step").max = lastStep();
  $("step").value = step;
  $("step-label").textContent = `${step} / ${lastStep()}`;
  $("first").disabled = $("back").disabled = step === 0;
  $("last").disabled = $("forward").disabled = ended;
  const { id } = replay;
  $("hand-title").textContent = id.type === "rig" ? "安排的牌局" : `第 ${id.hand + 1} 局 ${handTitle(replay)}`;
  $("prev-hand").disabled = id.type === "rig" || id.hand === 0;
  $("next-hand").disabled = id.type === "rig" || id.hand + 1 >= state.hands.length;
  const key = id.type === "rig" ? `rig=${id.what}&seed=${id.seed}` : `seed=${id.seed}&hand=${id.hand}`;
  history.replaceState(null, "", `#${key}&step=${step}`);
}

function drawLog() {
  $("log").replaceChildren(...state.replay.frames.map((frame, index) =>
    node("li", {}, node("button", {
      textContent: frame.log.join("，"),
      onclick: () => { stop(); goTo(index); },
    }))));
}

function drawHands() {
  if (!state.hands.length) {
    $("hands").replaceChildren(node("p", { className: "muted", textContent: "安排的牌局只有一局。" }));
    return;
  }
  const { id } = state.replay;
  const rows = state.hands.map((hand, index) => {
    const { result: r } = hand;
    const text = r.winner === null ? "流局" : summaryText(r);
    const current = index === id.hand;
    return node("tr", { attrs: current ? { "aria-current": "true" } : {} },
      node("td", {}, node("button", { textContent: handTitle(hand), onclick: () => open({ ...id, hand: index }) })),
      node("td", { textContent: text }));
  });
  const { result } = state.hands.at(-1);
  $("hands").replaceChildren(
    node("table", {}, node("tbody", {}, ...rows)),
    node("table", {},
      node("thead", {}, node("tr", {}, ...["終局點數", ...PLAYERS].map((name, i) =>
        node("th", { className: i ? "num" : "", textContent: name })))),
      node("tbody", {}, node("tr", {}, node("td", { textContent: result.match_aborted ? "中止" : "" }), ...result.scores_after.map(pointsCell)))),
  );
}

function showTab(name) {
  for (const tab of ["log", "hands"]) {
    $(tab).hidden = tab !== name;
    $(`tab-${tab}`).setAttribute("aria-selected", String(tab === name));
  }
}

// ---- 操作 ----

const step = (change) => { stop(); goTo(state.step + change); };
const randomMatch = () => open({ type: "match", seed: Math.floor(Math.random() * 1e6), hand: 0 });

$("match-form").onsubmit = (event) => {
  event.preventDefault();
  open({ type: "match", seed: Number($("seed").value), hand: 0 });
};
$("find-form").onsubmit = (event) => { event.preventDefault(); find($("topic").value); };
$("random-match").onclick = randomMatch;
$("prev-hand").onclick = () => moveHand(-1);
$("next-hand").onclick = () => moveHand(1);
$("first").onclick = () => { stop(); goTo(0); };
$("last").onclick = () => { stop(); goTo(Infinity); };
$("back").onclick = () => step(-1);
$("forward").onclick = () => step(1);
$("play").onclick = togglePlay;
$("speed").onchange = () => { if (timer) { stop(); togglePlay(); } };
$("step").oninput = (event) => { stop(); goTo(Number(event.target.value)); };
$("tab-log").onclick = () => showTab("log");
$("tab-hands").onclick = () => showTab("hands");

const KEYS = {
  ArrowLeft: () => step(-1),
  ArrowRight: () => step(1),
  Home: () => { stop(); goTo(0); },
  End: () => { stop(); goTo(Infinity); },
  PageUp: () => moveHand(-1),
  PageDown: () => moveHand(1),
  " ": togglePlay,
};
document.addEventListener("keydown", (event) => {
  const busy = event.target.closest("input, select") || (event.key === " " && event.target.closest("button"));
  if (busy || event.ctrlKey || event.altKey || event.metaKey || !KEYS[event.key]) return;
  event.preventDefault();
  KEYS[event.key]();
});

async function start() {
  const topics = await request("/api/topics");
  const groups = Map.groupBy(topics, (topic) => topic.group);
  $("topic").replaceChildren(...[...groups].map(([label, items]) =>
    node("optgroup", { label }, ...items.map((topic) =>
      node("option", { value: topic.key, textContent: topic.label + (topic.rigged ? "（安排起手牌）" : "") })))));
  const saved = new URLSearchParams(location.hash.slice(1));
  const seed = Number(saved.get("seed") ?? 1);
  const id = saved.get("rig")
    ? { type: "rig", what: saved.get("rig"), seed }
    : { type: "match", seed, hand: Number(saved.get("hand") ?? 0) };
  open(id, Number(saved.get("step") ?? 0));
}

start().catch(() => notify("連不到伺服器，請確認 playground 還在執行後重新整理。"));
