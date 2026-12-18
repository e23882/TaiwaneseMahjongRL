import { lineChart } from "/chart.js";

const REFRESH_MS = 10_000;
const SWITCH_DRAW_RATE = 0.35; // 與 trainer/config.toml 的 switch_draw_rate 相同
const STATES = { running: "訓練中", paused: "已暫停", stopped: "沒有在訓練", empty: "還沒有訓練紀錄" };
const STAGES = { practice: "單局練習", match: "打整將" };
const $ = (id) => document.getElementById(id);

const percent = (value) => `${(value * 100).toFixed(value > 0 && value < 0.1 ? 1 : 0)}%`;
const points = (value) => `${value > 0 ? "+" : value < 0 ? "−" : ""}${Math.abs(value).toFixed(0)}`;
const whole = (value) => Math.round(value).toLocaleString("zh-TW");
const decimal = (value) => value.toFixed(1);
const rate = (value) => (value === 0 ? "0" : value.toExponential(1).replace("e-", " × 10⁻").replace(/⁻(\d)$/, (_, d) => `⁻${"⁰¹²³⁴⁵⁶⁷⁸⁹"[d]}`));
const hours = (value) => `${+value.toFixed(value < 10 ? 2 : 1)} 小時`;

function duration(seconds) {
  if (seconds < 90) return `${Math.round(seconds)} 秒`;
  if (seconds < 5400) return `${Math.round(seconds / 60)} 分鐘`;
  return seconds < 172800 ? `${Math.round(seconds / 3600)} 小時` : `${Math.round(seconds / 86400)} 天`;
}

function node(tag, textContent = "", ...children) {
  const element = Object.assign(document.createElement(tag), { textContent });
  element.append(...children);
  return element;
}

function stat(label, value, note) {
  const element = node("div", "", node("span", label), node("b", value), node("small", note));
  element.className = "stat";
  return element;
}

function table(element, headings, rows, empty) {
  if (!rows.length) {
    element.replaceChildren(node("caption", empty));
    return;
  }
  const line = (cells, tag) => node("tr", "", ...cells.map((cell) => node(tag, cell)));
  element.replaceChildren(
    node("thead", "", line(headings, "th")),
    node("tbody", "", ...rows.map((cells) => line(cells, "td"))),
  );
}

function drawStatus({ state, age_seconds: age, round_seconds: round }) {
  $("state").textContent = STATES[state];
  $("state").dataset.state = state;
  document.title = `${STATES[state]}｜訓練狀態`;
  const last = age === null ? "" : `上一輪在 ${duration(age)}前完成`;
  const detail = {
    running: `${last}，一輪約 ${duration(round ?? 0)}`,
    paused: `${last}。雙擊 trainer\\resume.cmd 繼續`,
    stopped: `${last}。雙擊 trainer\\train.cmd 開始`,
    empty: "雙擊 trainer\\train.cmd 開始",
  };
  $("detail").textContent = detail[state];
}

function drawTiles(latest) {
  if (!latest) return $("tiles").replaceChildren();
  const practice = latest.stage === "practice";
  $("tiles").replaceChildren(
    stat("階段", STAGES[latest.stage], practice ? `流局率連續 5 輪平均低於 ${percent(SWITCH_DRAW_RATE)} 後改打整將` : "一將四圈，含連莊"),
    stat("流局率", percent(latest.draw_rate), `自摸 ${percent(latest.self_draw_rate)}`),
    stat("累計局數", whole(latest.total_hands), `第 ${whole(latest.iteration)} 輪`),
    stat("累計訓練", hours(latest.hours), "不含暫停的時間"),
    stat("因連莊過多作廢", practice ? "不適用" : `${latest.aborted_matches} 將`, practice ? "打整將後才會發生" : "最近一輪"),
    stat("學習率", latest.learning_rate == null ? "3.0 × 10⁻⁴" : rate(latest.learning_rate), "依累計局數慢慢調降"),
  );
}

function drawCharts(history, evals) {
  const series = (name, key, error) => ({
    name,
    points: history.filter((r) => r[key] != null).map((r) => ({ x: r.hours, y: r[key], error: error && r[error] })),
  });
  // 評測只記版本編號，換算成當時的累計訓練時數
  const hoursAt = (iteration) => history.find((r) => r.iteration >= iteration)?.hours ?? history.at(-1)?.hours ?? 0;
  const examiner = (name) => ({
    name,
    points: evals.filter((r) => r.examiner === name)
      .map((r) => ({ x: hoursAt(Number(r.snapshot)), y: r.points, error: r.error }))
      .sort((a, b) => a.x - b.x),
  });
  const even = { value: 0, label: "平手 0" };
  lineChart($("draws"), [series("流局率", "draw_rate")], {
    label: "流局率隨訓練時數的變化", format: percent, formatX: hours, include: [0, 1],
    reference: { value: SWITCH_DRAW_RATE, label: `門檻 ${percent(SWITCH_DRAW_RATE)}` }, empty: "還沒有資料",
  });
  lineChart($("tai"), [series("平均台數", "mean_tai")], {
    label: "胡牌平均台數隨訓練時數的變化", format: decimal, formatX: hours, include: [0], empty: "還沒有資料",
  });
  lineChart($("greedy"), [series("平均得分", "greedy_points", "greedy_error")], {
    label: "對簡單玩家的平均得分", format: points, formatX: hours, reference: even, empty: "第 20 輪後才有第一筆",
  });
  lineChart($("rate"), [series("學習率", "learning_rate")], {
    label: "學習率隨訓練時數的變化", format: rate, formatX: hours, include: [0],
    empty: "重新啟動訓練後才有紀錄；之前固定為 3.0 × 10⁻⁴",
  });
  lineChart($("exploiter"), [series("exploiter 平均得分", "exploiter_points")], {
    label: "exploiter 對目前版本的平均得分", format: points, formatX: hours, reference: even,
    empty: "還沒開啟：config.toml 的 exploiter_table_rate 大於 0、打整將時才會出現",
  });
  lineChart($("examiners"), [examiner("efficiency"), examiner("winrate")], {
    label: "對考官的平均得分", format: points, formatX: hours, reference: even, empty: "平日 17:00 後或週末才會開始評測",
  });
}

function drawTables(recent, evals) {
  const optional = (value, format) => (value == null ? "–" : format(value));
  table($("recent"),
    ["輪", "階段", "流局率", "自摸率", "平均台數", "決策數", "一輪時間", "對簡單玩家", "胡牌率", "放銃率"],
    recent.map((r) => [
      whole(r.iteration), STAGES[r.stage], percent(r.draw_rate), percent(r.self_draw_rate), decimal(r.mean_tai),
      whole(r.decisions), duration(r.play_seconds + r.update_seconds), optional(r.greedy_points, points),
      optional(r.greedy_win_rate, percent), optional(r.greedy_deal_in_rate, percent),
    ]), "還沒有紀錄");
  table($("evals"), ["版本（輪）", "考官", "平均得分", "誤差", "胡牌率", "放銃率", "局數"],
    [...evals].reverse().slice(0, 40).map((r) => [
      whole(Number(r.snapshot)), r.examiner, points(r.points), `± ${r.error.toFixed(0)}`,
      percent(r.win_rate), percent(r.deal_in_rate), whole(r.hands),
    ]), "平日 17:00 後或週末才會開始評測");
}

/** snapshots/0000541 → 第 541 輪；exploiters/0001 → exploiter 第 1 代。 */
function opponentName(name) {
  const [folder, number] = name.split("/");
  return folder === "exploiters" ? `exploiter 第 ${Number(number)} 代` : `第 ${whole(Number(number))} 輪`;
}

const POOL_ROWS = 30;

function drawPool(pool) {
  const rows = [...pool].sort((a, b) => b.chance - a.chance).slice(0, POOL_ROWS);
  table($("pool"), ["對手", "被挑中機率", "已對打局數", "目前版本每局平均得分"],
    rows.map((r) => [opponentName(r.name), percent(r.chance), whole(r.hands), r.points == null ? "–" : points(r.points)]),
    "第一個歷史版本存好後才會有對手");
  const shown = pool.length > POOL_ROWS ? `，只列機率最高的 ${POOL_ROWS} 個` : "";
  $("pool-note").textContent = `共 ${pool.length} 個對手${shown}。得分高於 0 表示目前版本贏過對方。`;
}

async function refresh() {
  try {
    const response = await fetch("/api/training");
    const data = await response.json();
    if (!response.ok) throw new Error(data.error);
    $("notice").hidden = true;
    drawStatus(data);
    drawTiles(data.recent[0]);
    // 正在看圖上的數值時先不重畫，避免提示跳掉
    if (!document.querySelector(".plot:hover, .plot :focus")) drawCharts(data.points, data.evals);
    drawTables(data.recent, data.evals);
    drawPool(data.pool);
  } catch (error) {
    $("notice").textContent = error instanceof TypeError
      ? "連不到 playground，畫面停在上次的資料。訓練本身不受影響。"
      : error.message;
    $("notice").hidden = false;
  }
}

refresh();
setInterval(refresh, REFRESH_MS);
