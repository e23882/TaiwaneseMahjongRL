import {
  PLACES, PLAYERS, WINDS, drawResult, drawRiver, drawSeat, handTitle, node, request, signed,
} from "/board.js";
import { tileElement } from "/tiles.js";
import { drawAdvice } from "/advice.js";

const HUMAN = 0;
const SIMPLE = "greedy";
const SAVED = "mahjong-play-id";
const ADVICE = "mahjong-play-advice";
const ADVISOR = "mahjong-play-advisor";
const KINDS = { chi: "吃", pon: "碰", kan: "槓", win: "胡", pass: "過" };
const $ = (id) => document.getElementById(id);

/** view: 伺服器給的牌局；shown: 已播到第幾格；busy: 等待伺服器；focus: 這局打完後選來看解說的那一格。 */
let state = { view: null, shown: 0, busy: false, focus: null };
let timer = null;
/** 問過的解說，鍵為「對局|局|步|版本」，值為 { data } 或 { error }；問題中為 null。 */
const explained = new Map();

function update(change) {
  state = { ...state, ...change };
  draw();
}

function notify(message) {
  $("notice").textContent = message;
  $("notice").hidden = !message;
}

const explain = (error) => (error instanceof TypeError
  ? "連不到伺服器，請確認 playground 還在執行。對局已存檔，重新啟動後可以繼續。"
  : error.message);

// ---- 牌局進行 ----

/** 送出請求並播放之後的過程；失敗時留在原本的畫面，可以再按一次。 */
async function send(path, body) {
  if (state.busy) return;
  update({ busy: true });
  try {
    const view = await request(path, body);
    notify("");
    const same = state.view?.id === view.id && state.view.hand_index === view.hand_index;
    if (!same) state = { ...state, focus: null };
    show(view, same ? state.shown : 0);
  } catch (error) {
    notify(explain(error));
    update({ busy: false });
  }
}

function show(view, from) {
  localStorage.setItem(SAVED, view.id);
  $("setup").hidden = true;
  $("game").hidden = $("actions").hidden = false;
  update({ view, shown: from, busy: false });
  play();
}

const caughtUp = () => state.shown === state.view.frames.length - 1;

/** 一格一格播放電腦的動作，直到輪到自己。 */
function play() {
  clearTimeout(timer);
  if (caughtUp()) return;
  timer = setTimeout(() => {
    update({ shown: state.shown + 1 });
    play();
  }, Number($("speed").value));
}

function act(action) {
  const { id, hand_index, turn } = state.view;
  return send("/api/play/act", { id, hand_index, turn, action });
}

function nextHand() {
  const { id, hand_index } = state.view;
  return send("/api/play/next", { id, hand_index });
}

// ---- 畫面 ----

function draw() {
  const { view, shown, busy } = state;
  if (!view) return;
  const ready = caughtUp() && !busy;
  const result = caughtUp() ? view.result : null;
  // 看解說時，牌桌回到做決定之前
  const frame = view.frames[result && state.focus != null ? state.focus - 1 : shown];
  const choices = ready ? view.choices : [];
  const discards = new Map(choices.filter((c) => c.kind === "discard").map((c) => [c.tiles[0], c.index]));
  const pick = (tile, mark = "") => {
    if (!discards.has(tile)) return undefined;
    const element = tileElement(tile, mark);
    const button = node("button", { className: `pick ${mark}`, onclick: () => act(discards.get(tile)) }, element);
    button.setAttribute("aria-label", `打 ${element.title}`);
    return button;
  };
  const names = [`${PLAYERS[HUMAN]}（你）`, ...view.opponents.map((key, i) => `${PLAYERS[i + 1]} ${shortName(key)}`)];
  PLACES.forEach((place, seat) => {
    drawSeat(document.querySelector(`.seat[data-place=${place}]`), seat, frame, {
      hand: view, result, name: names[seat], pick: seat === HUMAN ? pick : undefined,
    });
    drawRiver(document.querySelector(`.river[data-place=${place}]`), seat, frame);
  });
  $("info").replaceChildren(`${WINDS[view.round_wind]}風圈`, node("b", { textContent: frame.draws_left }), "張可摸");
  $("title").textContent = `第 ${view.hand_index + 1} 局 ${handTitle(view)}`;
  $("result").hidden = !result;
  if (result) drawResult($("result"), result, view);
  drawLog(result);
  drawActions(choices, result);
  drawExplanation(names, choices, result);
}

/** 這局打完後，每一步都可以點來看解說。 */
function drawLog(result) {
  const { view, shown, focus } = state;
  const line = (frame, index) => {
    const text = frame.log.join("，");
    if (!result || frame.step == null) return node("li", { textContent: text });
    const button = node("button", { textContent: text, onclick: () => update({ focus: index }) });
    if (index === focus) button.setAttribute("aria-current", "step");
    return node("li", {}, button);
  };
  $("log").replaceChildren(...view.frames.slice(0, shown + 1).map(line));
  if (focus == null) $("log").lastChild.scrollIntoView({ block: "nearest" });
}

// ---- AI 解說 ----

const adviceOn = () => localStorage.getItem(ADVICE) !== "off";

function versionName(key) {
  return `AI（練 ${Number(key)} 輪）`;
}

function explanationTitle(data, names, now) {
  const ai = versionName(data.version);
  if (now) return `${ai}坐你的位置會這樣選：`;
  if (data.own) return `${names[data.seat]} 當時的考慮：`;
  return `${names[data.seat]} 的這一步，換 ${ai} 會這樣選：`;
}

/** 輪到自己時解說眼前這一步；這局打完後解說點選的那一步。 */
function drawExplanation(names, choices, result) {
  const panel = $("advice");
  panel.hidden = !adviceOn();
  if (panel.hidden) return;
  const { view, focus } = state;
  let turn = null;
  if (result && focus != null) turn = view.frames[focus].step;
  else if (choices.length) turn = view.turn;
  if (turn == null) {
    const hint = result ? "點下方過程中的任一步，看 AI 當時怎麼想；牌桌會回到那一步之前。" : "輪到你時，這裡會顯示 AI 對每個選擇的機率。";
    drawAdvice(panel, { hint });
    return;
  }
  const version = $("advisor").value;
  const key = [view.id, view.hand_index, turn, version].join("|");
  if (!explained.has(key)) ask(key, { id: view.id, hand_index: view.hand_index, turn, version: version || null });
  const found = explained.get(key);
  if (!found) drawAdvice(panel, { loading: true });
  else if (found.error) drawAdvice(panel, { error: found.error });
  else drawAdvice(panel, { title: explanationTitle(found.data, names, turn === view.turn && !result), data: found.data });
}

async function ask(key, body) {
  explained.set(key, null);
  try {
    explained.set(key, { data: await request("/api/play/explain", body) });
  } catch (error) {
    explained.set(key, { error: explain(error) });
  }
  draw();
}

/** 解說版本清單：預設最新。 */
function fillAdvisor(versions) {
  const saved = localStorage.getItem(ADVISOR) ?? "";
  const options = [node("option", { value: "", textContent: "最新版本" }),
    ...versions.map((v) => node("option", { value: v.key, textContent: versionLabel(v) }))];
  $("advisor").replaceChildren(...options);
  $("advisor").value = versions.some((v) => v.key === saved) ? saved : "";
}

$("advisor").onchange = () => {
  localStorage.setItem(ADVISOR, $("advisor").value);
  draw();
};
$("advice-on").checked = adviceOn();
$("advice-on").onchange = () => {
  localStorage.setItem(ADVICE, $("advice-on").checked ? "on" : "off");
  draw();
};

function drawActions(choices, result) {
  const { view, busy } = state;
  const buttons = choices.filter((c) => c.kind !== "discard").map((choice) => {
    const button = node("button", { className: choice.kind, onclick: () => act(choice.index) }, KINDS[choice.kind]);
    button.append(...(choice.kind === "win" ? [] : choice.tiles.map((tile) => tileElement(tile))));
    return button;
  });
  const canDiscard = choices.some((c) => c.kind === "discard");
  let prompt = "電腦出牌中";
  if (busy) prompt = "等待回應";
  else if (canDiscard) prompt = buttons.length ? "輪到你：點一張牌打出，或選擇" : "輪到你：點一張牌打出";
  else if (choices.length) prompt = "要不要？";
  else if (result) {
    const final = result.scores_after[HUMAN];
    const place = result.scores_after.filter((score) => score > final).length + 1;
    prompt = view.match_over ? `這一將結束，你 ${signed(final)} 點，第 ${place} 名` : `這局你 ${signed(result.payments[HUMAN])} 點`;
    buttons.push(view.match_over
      ? node("button", { className: "primary", textContent: "再打一將", onclick: openSetup })
      : node("button", { className: "primary", textContent: "下一局", onclick: nextHand }));
  }
  $("prompt").textContent = prompt;
  $("buttons").replaceChildren(...buttons);
}

// ---- 選對手 ----

const shortName = (key) => (key === SIMPLE ? "簡單玩家" : versionName(key));

function versionLabel({ iteration, hours }) {
  const time = hours == null ? "" : `，練 ${hours < 1 ? `${Math.round(hours * 60)} 分鐘` : `${hours.toFixed(1)} 小時`}`;
  return `第 ${iteration} 輪${time}`;
}

async function openSetup() {
  clearTimeout(timer);
  try {
    const versions = await request("/api/versions");
    fillAdvisor(versions);
    const options = () => [
      ...versions.map((v, i) => node("option", { value: v.key, textContent: versionLabel(v) + (i ? "" : "（最新）") })),
      node("option", { value: SIMPLE, textContent: "簡單玩家（只求湊牌）" }),
    ];
    for (const select of document.querySelectorAll("#setup select")) select.replaceChildren(...options());
    $("resume").hidden = !localStorage.getItem(SAVED);
    $("setup").hidden = false;
    $("game").hidden = $("actions").hidden = true;
    $("title").textContent = "下場對打";
    notify("");
  } catch (error) {
    notify(explain(error));
  }
}

const seatSelects = () => [...document.querySelectorAll("[name=opponent]")];
$("all").onchange = () => seatSelects().forEach((select) => { select.value = $("all").value; });
$("setup").onsubmit = (event) => {
  event.preventDefault();
  send("/api/play/new", { opponents: seatSelects().map((select) => select.value) });
};
$("open-setup").onclick = openSetup;

/** 接續存檔，直接顯示最新的局面。 */
async function resume() {
  try {
    const view = await request(`/api/play?id=${localStorage.getItem(SAVED)}`);
    notify("");
    show(view, view.frames.length - 1);
  } catch (error) {
    await openSetup();
    notify(explain(error));
  }
}
$("resume").onclick = resume;

request("/api/versions").then(fillAdvisor).catch(() => fillAdvisor([]));
if (localStorage.getItem(SAVED)) resume();
else openSetup();
