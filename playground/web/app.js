import { tileElement, tileName } from "/tiles.js";

const PLAYERS = ["甲", "乙", "丙", "丁"];
const WINDS = ["東", "南", "西", "北"];
// 甲固定在下方，下家在右手邊
const PLACES = ["bottom", "right", "top", "left"];
const $ = (id) => document.getElementById(id);

/** 目前的畫面狀態；每次變更都換成新物件再重畫。 */
let state = { replay: null, step: 0, hands: [], lastFind: null };
let timer = null;
let loading = 0;

// ---- 小工具 ----

function node(tag, props = {}, ...children) {
  const { data, attrs, ...rest } = props;
  const element = Object.assign(document.createElement(tag), rest);
  Object.assign(element.dataset, data);
  Object.entries(attrs ?? {}).forEach(([key, value]) => element.setAttribute(key, value));
  element.append(...children.filter((child) => child != null));
  return element;
}

const signed = (points) => (points > 0 ? `+${points}` : `${points}`).replace("-", "−");
const tone = (points) => (points > 0 ? "gain" : points < 0 ? "loss" : "");
const pointsCell = (points) => node("td", { className: `num ${tone(points)}`, textContent: signed(points) });

async function request(path) {
  const response = await fetch(path);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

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

const isBlocked = (seat) => seat.forbidden.some((tile) => seat.hand.includes(tile));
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

const windOf = (seat, dealer) => WINDS[(seat - dealer + 4) % 4];
const handTitle = ({ round_wind, dealer, streak }) =>
  `${WINDS[round_wind]}風圈 ${PLAYERS[dealer]}莊${streak ? ` 連${streak}` : ""}`;

function draw() {
  const { replay, step } = state;
  const frame = replay.frames[step];
  const ended = step === lastStep();
  PLACES.forEach((place, seat) => {
    drawSeat(document.querySelector(`.seat[data-place=${place}]`), seat, frame, ended);
    drawRiver(document.querySelector(`.river[data-place=${place}]`), seat, frame);
  });
  $("info").replaceChildren(
    `${WINDS[replay.round_wind]}風圈`,
    node("b", { textContent: frame.draws_left }),
    "張可摸",
  );
  $("result").hidden = !ended;
  if (ended) drawResult();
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

function drawSeat(element, seat, frame, ended) {
  const { replay } = state;
  const { result } = replay;
  const view = frame.seats[seat];
  const score = ended ? result.scores_after[seat] : replay.scores_before[seat];
  const change = ended ? result.payments[seat] : 0;
  const won = ended && result.winner === seat;
  // 胡別人的牌時，那張牌不在手牌裡，另外補上
  const extra = won && result.outcome !== "自摸" ? result.tile : null;
  element.classList.toggle("acting", frame.actor === seat || won);
  element.replaceChildren(
    node("div", { className: "who" },
      node("strong", { textContent: PLAYERS[seat] }),
      node("span", { textContent: `${windOf(seat, replay.dealer)}家` }),
      seat === replay.dealer ? node("span", { className: "badge", textContent: replay.streak ? `莊 連${replay.streak}` : "莊" }) : null,
      view.locked ? node("span", { className: "badge", textContent: "過水" }) : null,
      node("span", { className: "score", textContent: `${signed(score)} 點`.replace("+", "") + (change ? `（${signed(change)}）` : "") }),
      view.waits.length
        ? node("span", { className: "waits" }, "聽", ...view.waits.map((tile) => tileElement(tile)))
        : null,
    ),
    node("div", { className: "tiles" },
      node("span", { className: "group" },
        ...view.hand.map((tile) => tileElement(tile, view.forbidden.includes(tile) && "blocked")),
        view.drawn != null ? tileElement(view.drawn, "drawn") : null,
        extra != null ? tileElement(extra, "drawn", "won") : null,
      ),
      ...view.melds.map((meld) => node("span", { className: "group meld", data: { kind: meld.kind } },
        ...meld.tiles.map((tile) => tileElement(tile, meld.concealed && "covered")))),
      view.flowers.length
        ? node("span", { className: "group flowers" }, ...view.flowers.map((tile) => tileElement(tile)))
        : null,
    ),
    isBlocked(view)
      ? node("div", { className: "hint", textContent: `剛吃碰，這次不能打 ${view.forbidden.map(tileName).join("、")}` })
      : "",
  );
}

function drawRiver(element, seat, frame) {
  const latest = frame.discards.length - 1;
  element.replaceChildren(...frame.discards.flatMap((discard, index) =>
    discard.seat === seat
      ? [tileElement(discard.tile, discard.claimed && "claimed", index === latest && "latest")]
      : []));
}

function drawResult() {
  const { result: r, dealer, streak } = state.replay;
  const abort = r.match_aborted
    ? node("p", { textContent: "連莊超過 20 次，這一將中止，資料不列入訓練。" })
    : null;
  if (r.winner === null) {
    $("result").replaceChildren(
      node("h2", { textContent: "流局" }),
      node("p", { textContent: "沒有人付點，莊家連莊。" }),
      abort ?? "",
    );
    return;
  }
  const row = (label, tai, className = "") => node("tr", { className },
    node("td", { textContent: label }), node("td", { className: "num", textContent: `${tai} 台` }));
  const losers = [0, 1, 2, 3].filter((seat) => r.payments[seat] < 0);
  const payment = (seat) => {
    const withDealer = seat === dealer || r.winner === dealer;
    const tai = r.hand_tai + (withDealer ? r.dealer_tai : 0);
    return node("tr", {},
      node("td", { textContent: `${PLAYERS[seat]}付` }),
      node("td", { textContent: `${r.base} + ${r.per_tai} × ${tai} 台${withDealer ? "（含莊家台）" : ""}` }),
      node("td", { className: "num", textContent: -r.payments[seat] }));
  };
  const how = r.outcome === "自摸" ? "自摸" : `${r.outcome}，${PLAYERS[r.payer]}獨付`;
  const dealerNote = streak ? `莊家 1 台、連${streak}拉${streak} ${r.dealer_tai - 1} 台` : "莊家";
  $("result").replaceChildren(
    node("h2", { textContent: `${PLAYERS[r.winner]}胡牌（${how}）` }),
    node("table", {}, node("tbody", {},
      ...(r.items.length ? r.items.map((item) => row(item.label, item.tai)) : [row("沒有計台的牌型", 0)]),
      row("手牌合計", r.hand_tai, "total"),
      losers.some((seat) => seat === dealer) || r.winner === dealer ? row(`另加：${dealerNote}`, r.dealer_tai) : null)),
    node("table", {}, node("tbody", {}, ...losers.map(payment),
      node("tr", { className: "total" },
        node("td", { textContent: `${PLAYERS[r.winner]}得` }), node("td"),
        node("td", { className: "num gain", textContent: signed(r.payments[r.winner]) })))),
    abort ?? "",
  );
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
