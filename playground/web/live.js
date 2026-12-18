import { PLACES, PLAYERS, WINDS, drawResult, drawRiver, drawSeat, handTitle, node, request } from "/board.js";
import { SUITS, drawTable, facesReady } from "/wall.js";

const REFRESH_MS = 1000;
const PLAYBACK_MS = 700;
const $ = (id) => document.getElementById(id);

// 舊網址記著範例牌局的位置，轉到新的頁面
if (/seed=/.test(location.hash)) location.replace(`/replay${location.hash}`);

let wall = { time: 0, tables: [] };
/** 放大的那一桌；follow 為真時跟著即時進度，否則停在讀到的這一局。 */
let detail = null;
let playback = null;

function explain(error) {
  return error instanceof TypeError ? "連不到 playground，畫面停在最後的狀況。訓練不受影響。" : error.message;
}

function notify(message) {
  $("notice").textContent = message;
  $("notice").hidden = !message;
}

function statusText({ phase, iteration, stage, age_seconds: age }) {
  const round = `第 ${iteration} 輪${stage === "practice" ? "（單局練習）" : ""}`;
  return {
    play: `${round}對局中`,
    learn: `${round}已打完，AI 正在學習，幾分鐘後開始下一輪`,
    stopped: `沒有在更新，這是 ${Math.round(age / 60)} 分鐘前的牌桌`,
  }[phase];
}

// ---- 所有牌桌 ----

function lastText({ done, last }) {
  if (!last) return "";
  const text = last.winner === null ? "流局" : `${PLAYERS[last.winner]}${last.outcome === "自摸" ? "自摸" : "胡"} ${last.tai} 台`;
  return `，${done ? "最後" : "上局"}${text}`;
}

function drawWall() {
  const { tables } = wall;
  if ($("wall").childElementCount !== tables.length) {
    $("wall").replaceChildren(...tables.map((_, index) => node("button", {
      className: "thumb", onclick: () => openDetail(index),
    }, node("canvas"), node("span"))));
  }
  [...$("wall").children].forEach((thumb, index) => {
    const table = tables[index];
    const [canvas, caption] = thumb.children;
    drawTable(canvas, table);
    caption.textContent = `${index + 1}桌 第${table.hand_number}局${lastText(table)}`;
    thumb.setAttribute("aria-label", `放大第 ${index + 1} 桌，${WINDS[table.round_wind]}風圈第 ${table.hand_number} 局`);
  });
}

async function refreshWall() {
  const view = await request(`/api/live?since=${wall.time}`);
  if (view.tables) {
    wall = { time: view.time, tables: view.tables };
    drawWall();
  }
  const left = wall.tables.filter((table) => !table.done).length;
  $("status").textContent = statusText(view) + (view.phase === "play" ? `，${left} / ${wall.tables.length} 桌進行中` : "");
  $("wall").classList.toggle("idle", view.phase === "stopped");
}

// ---- 放大一桌 ----

async function openDetail(index) {
  stopPlayback();
  detail = { index, view: null, step: 0, follow: true };
  if (!$("detail").open) $("detail").showModal();
  await refresh();
}

async function refreshDetail() {
  const { index } = detail;
  const view = await request(`/api/live/table?index=${index}`);
  // 等待期間可能已換桌、關閉或改成自己操作
  if (detail?.index !== index || !detail.follow) return;
  detail = { ...detail, view, step: view.frames.length - 1 };
  drawDetail();
}

/** 不是目前版本的座位要標出來。 */
function seatNote(view, seat) {
  if (view.exploiter_seats?.[seat]) return "（找弱點的 AI）";
  return view.old_seats[seat] ? "（舊版 AI）" : "";
}

function drawDetail() {
  const { index, view, step, follow } = detail;
  if (!view) return;
  const last = view.frames.length - 1;
  const frame = view.frames[step];
  const result = step === last ? view.result : null;
  PLACES.forEach((place, seat) => {
    drawSeat($("detail").querySelector(`.seat[data-place=${place}]`), seat, frame, {
      hand: view, result, name: PLAYERS[seat] + seatNote(view, seat),
    });
    drawRiver($("detail").querySelector(`.river[data-place=${place}]`), seat, frame);
  });
  $("info").replaceChildren(`${WINDS[view.round_wind]}風圈`, node("b", { textContent: frame.draws_left }), "張可摸");
  $("result").hidden = !result;
  if (result) drawResult($("result"), result, view);
  $("log").replaceChildren(...view.frames.map((f, i) =>
    node("li", { textContent: f.log.join("，"), attrs: i === step ? { "aria-current": "true" } : {} })));
  $("log").children[step].scrollIntoView({ block: "nearest" });
  $("detail-title").textContent = `第 ${index + 1} 桌 第 ${view.hand_number} 局 ${handTitle(view)}`;
  $("detail-status").textContent = follow ? statusText(view) : "停在這一局，可以慢慢看";
  $("follow").setAttribute("aria-pressed", String(follow));
  $("step").max = last;
  $("step").value = step;
  $("step-label").textContent = `${step} / ${last}`;
  $("first").disabled = $("back").disabled = step === 0;
  $("forward").disabled = step === last;
  $("previous-table").disabled = index === 0;
  $("next-table").disabled = index + 1 >= wall.tables.length;
  $("play").textContent = playback ? "暫停" : "播放這局";
}

/** 自己操作時不再跟著即時進度，這一局會保留在畫面上。 */
function goTo(step) {
  if (!detail?.view) return;
  const last = detail.view.frames.length - 1;
  detail = { ...detail, follow: false, step: Math.max(0, Math.min(step, last)) };
  if (detail.step === last) stopPlayback();
  drawDetail();
}

function stopPlayback() {
  clearInterval(playback);
  playback = null;
}

function togglePlayback() {
  if (!detail?.view) return;
  if (playback) {
    stopPlayback();
    return drawDetail();
  }
  if (detail.follow || detail.step === detail.view.frames.length - 1) goTo(0);
  playback = setInterval(() => goTo(detail.step + 1), PLAYBACK_MS);
  drawDetail();
}

const move = (change) => { stopPlayback(); goTo(detail.step + change); };
const switchTable = (change) => {
  const index = detail.index + change;
  if (index >= 0 && index < wall.tables.length) openDetail(index);
};

// ---- 更新 ----

async function refresh() {
  try {
    if (!detail) await refreshWall();
    else if (detail.follow) await refreshDetail();
    notify("");
  } catch (error) {
    notify(explain(error));
    if (detail) $("detail-status").textContent = explain(error);
    else if (!wall.tables.length) $("status").textContent = "";
  }
}

async function loop() {
  // 分頁在背景時不更新，訓練程式也就不必輸出
  if (!document.hidden) await refresh();
  setTimeout(loop, REFRESH_MS);
}

$("suits").append(...SUITS.map(([name, color]) => {
  const swatch = node("i");
  swatch.style.background = color;
  return node("span", {}, swatch, name);
}));
$("size").onchange = () => {
  const size = $("size").value;
  $("wall").style.setProperty("--thumb", `${size}px`);
  $("wall").dataset.size = size;
  drawWall();
};
window.addEventListener("resize", drawWall);
$("close").onclick = () => $("detail").close();
$("detail").onclose = () => { stopPlayback(); detail = null; refresh(); };
$("follow").onclick = () => openDetail(detail.index);
$("first").onclick = () => move(-Infinity);
$("back").onclick = () => move(-1);
$("forward").onclick = () => move(1);
$("play").onclick = togglePlayback;
$("step").oninput = (event) => { stopPlayback(); goTo(Number(event.target.value)); };
$("previous-table").onclick = () => switchTable(-1);
$("next-table").onclick = () => switchTable(1);
document.addEventListener("keydown", (event) => {
  if (!detail || event.target.closest("input, select") || event.ctrlKey || event.altKey || event.metaKey) return;
  const action = {
    ArrowLeft: () => move(-1), ArrowRight: () => move(1), Home: () => move(-Infinity),
    PageUp: () => switchTable(-1), PageDown: () => switchTable(1),
  }[event.key];
  if (!action) return;
  event.preventDefault();
  action();
});

facesReady.then(drawWall, () => notify("牌面圖片載入失敗，請重新整理。"));
loop();
