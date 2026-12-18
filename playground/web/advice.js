// AI 解說面板：列出某一步每個合法選擇的機率。
import { node } from "/board.js";
import { tileElement } from "/tiles.js";

const VERBS = { discard: "打", chi: "吃", pon: "碰", kan: "槓", win: "胡", pass: "過" };
const SHOWN = 6;

const percent = (p) => (p >= 0.995 ? "100%" : p < 0.005 ? "<1%" : `${Math.round(p * 100)}%`);

function label(option) {
  const tiles = option.kind === "win" ? [] : option.tiles.map((tile) => tileElement(tile));
  return node("span", { className: "what" }, VERBS[option.kind], ...tiles);
}

function row(option, { top, chosen }) {
  const marks = [top && "AI 首選", chosen && "實際"].filter(Boolean);
  // 用 CSSOM 設寬度；頁面的 CSP 不允許 style 屬性
  const fill = node("span");
  fill.style.width = `${option.probability * 100}%`;
  const bar = node("span", { className: "bar" }, fill);
  const tags = marks.length
    ? node("span", { className: "tags" }, ...marks.map((text) => node("span", { className: "tag", textContent: text })))
    : null;
  return node("li", { className: chosen ? "chosen" : "" },
    label(option), node("span", { className: "chance", textContent: percent(option.probability) }), tags, bar);
}

/**
 * 畫出解說。data 是伺服器的回覆，options 已由高到低排序；
 * 沒有 data 時依序顯示 loading、error 或 hint。
 * @param {HTMLElement} element
 * @param {{ title?: string, data?: object | null, error?: string, loading?: boolean, hint?: string }} advice
 */
export function drawAdvice(element, { title = "", data = null, error = "", loading = false, hint = "" }) {
  const body = [];
  if (title) body.push(node("p", { className: "about", textContent: title }));
  if (loading) body.push(node("p", { className: "muted", textContent: "AI 思考中…" }));
  else if (error) body.push(node("p", { className: "muted", textContent: error }));
  else if (data) {
    const chosen = data.options.find((o) => o.index === data.chosen);
    const top = data.options.slice(0, SHOWN);
    if (chosen && !top.includes(chosen)) top.push(chosen);
    const rest = data.options.filter((o) => !top.includes(o));
    const list = node("ol", { className: "options" },
      ...top.map((o, i) => row(o, { top: i === 0, chosen: o === chosen })));
    body.push(list);
    if (rest.length) {
      const share = rest.reduce((sum, o) => sum + o.probability, 0);
      body.push(node("p", { className: "muted", textContent: `其他 ${rest.length} 種選擇合計 ${percent(share)}` }));
    }
  } else if (hint) body.push(node("p", { className: "muted", textContent: hint }));
  element.querySelector(".content").replaceChildren(...body);
}
