// 折線圖：格線、參考線、誤差範圍、滑鼠與鍵盤提示。顏色取自 CSS 的 --series-N。
const NS = "http://www.w3.org/2000/svg";
const WIDTH = 560, HEIGHT = 230;
const PAD = { top: 14, right: 70, bottom: 30, left: 52 };

function svg(tag, attributes = {}, text) {
  const element = document.createElementNS(NS, tag);
  Object.entries(attributes).forEach(([key, value]) => element.setAttribute(key, value));
  if (text !== undefined) element.textContent = text;
  return element;
}

/** 取整齊的刻度，約 count 格。 */
export function ticks(low, high, count = 4) {
  const span = high - low || 1;
  const rough = span / count;
  const power = 10 ** Math.floor(Math.log10(rough));
  const step = [1, 2, 5, 10].map((m) => m * power).find((s) => s >= rough);
  const first = Math.floor(low / step + 1e-9), last = Math.ceil(high / step - 1e-9);
  return Array.from({ length: last - first + 1 }, (_, i) => +((first + i) * step).toPrecision(12));
}

/**
 * series: [{ name, points: [{ x, y, error? }] }]，x 由小到大。
 * options: { format, formatX, reference?: { value, label }, include?: 必須包含在縱軸內的值 }
 */
export function lineChart(container, series, options) {
  const { format, formatX, reference, include = [] } = options;
  const shown = series.filter((s) => s.points.length);
  if (!shown.length) {
    container.replaceChildren(Object.assign(document.createElement("p"), {
      className: "empty", textContent: options.empty,
    }));
    return;
  }
  const all = shown.flatMap((s) => s.points);
  const xs = all.map((p) => p.x);
  const ys = [
    ...all.flatMap((p) => [p.y - (p.error ?? 0), p.y + (p.error ?? 0)]),
    ...(reference ? [reference.value] : []), ...include,
  ];
  const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  const marks = ticks(Math.min(...ys), Math.max(...ys));
  const [y0, y1] = [marks[0], marks.at(-1)];
  const right = WIDTH - PAD.right, bottom = HEIGHT - PAD.bottom;
  const px = (x) => (x1 === x0 ? (PAD.left + right) / 2 : PAD.left + ((x - x0) / (x1 - x0)) * (right - PAD.left));
  const py = (y) => bottom - ((y - y0) / (y1 - y0 || 1)) * (bottom - PAD.top);

  const root = svg("svg", { viewBox: `0 0 ${WIDTH} ${HEIGHT}`, role: "img", tabindex: "0", "aria-label": options.label });
  for (const y of marks) {
    root.append(
      svg("line", { x1: PAD.left, x2: right, y1: py(y), y2: py(y), class: "grid" }),
      svg("text", { x: PAD.left - 8, y: py(y) + 4, class: "axis end" }, format(y)),
    );
  }
  const xMarks = x1 === x0 ? [x0] : ticks(x0, x1, 5).filter((x) => x >= x0 && x <= x1);
  xMarks.forEach((x) => root.append(svg("text", { x: px(x), y: HEIGHT - 8, class: "axis middle" }, formatX(x))));
  if (reference) {
    root.append(
      svg("line", { x1: PAD.left, x2: right, y1: py(reference.value), y2: py(reference.value), class: "reference" }),
      svg("text", { x: right + 6, y: py(reference.value) + 4, class: "axis" }, reference.label),
    );
  }
  shown.forEach((s) => {
    const slot = `s${series.indexOf(s) + 1}`;
    const line = s.points.map((p, i) => `${i ? "L" : "M"}${px(p.x)},${py(p.y)}`).join("");
    if (s.points.some((p) => p.error)) {
      const edge = (p, sign) => `${px(p.x)},${py(p.y + sign * (p.error ?? 0))}`;
      const band = [...s.points.map((p) => edge(p, 1)), ...[...s.points].reverse().map((p) => edge(p, -1))];
      root.append(svg("polygon", { points: band.join(" "), class: `band ${slot}` }));
    }
    const end = s.points.at(-1);
    root.append(
      svg("path", { d: line, class: `line ${slot}` }),
      svg("circle", { cx: px(end.x), cy: py(end.y), r: 4.5, class: `dot ${slot}` }),
    );
  });
  // 只有一條線時，直接在線尾標最新數值
  if (shown.length === 1) {
    const end = shown[0].points.at(-1);
    const near = reference && Math.abs(py(end.y) - py(reference.value)) < 14;
    root.append(svg("text", { x: px(end.x) + 9, y: py(end.y) + (near ? -8 : 4), class: "value" }, format(end.y)));
  }

  const hair = svg("line", { y1: PAD.top, y2: bottom, class: "hair", visibility: "hidden" });
  root.append(hair);
  const tip = Object.assign(document.createElement("div"), { className: "tip", hidden: true });
  const stops = [...new Set(xs)].sort((a, b) => a - b);
  let at = stops.length - 1;

  function show(index) {
    at = Math.max(0, Math.min(index, stops.length - 1));
    const x = stops[at];
    hair.setAttribute("x1", px(x));
    hair.setAttribute("x2", px(x));
    hair.setAttribute("visibility", "visible");
    const rows = shown.flatMap((s) => {
      const point = s.points.find((p) => p.x === x);
      if (!point) return [];
      const row = document.createElement("div");
      const key = Object.assign(document.createElement("i"), { className: `key s${series.indexOf(s) + 1}` });
      const error = point.error ? ` ± ${format(point.error).replace(/^\+/, "")}` : "";
      const value = Object.assign(document.createElement("b"), { textContent: format(point.y) + error });
      row.append(key, value, ` ${s.name}`);
      return [row];
    });
    tip.replaceChildren(Object.assign(document.createElement("div"), { className: "when", textContent: formatX(x) }), ...rows);
    tip.hidden = false;
    const ratio = px(x) / WIDTH;
    tip.style.left = `${ratio * 100}%`;
    tip.classList.toggle("flip", ratio > 0.6);
  }
  function hide() {
    tip.hidden = true;
    hair.setAttribute("visibility", "hidden");
  }
  root.addEventListener("pointermove", (event) => {
    const box = root.getBoundingClientRect();
    const x = ((event.clientX - box.left) / box.width) * WIDTH;
    const nearest = stops.reduce((best, s, i) => (Math.abs(px(s) - x) < Math.abs(px(stops[best]) - x) ? i : best), 0);
    show(nearest);
  });
  root.addEventListener("pointerleave", hide);
  root.addEventListener("focus", () => show(at));
  root.addEventListener("blur", hide);
  root.addEventListener("keydown", (event) => {
    const move = { ArrowLeft: -1, ArrowRight: 1 }[event.key];
    if (!move) return;
    event.preventDefault();
    show(at + move);
  });
  container.replaceChildren(root, tip);
}
