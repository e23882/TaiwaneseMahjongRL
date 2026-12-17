// 牌桌的共用畫面：座位、捨牌、結算。
import { backElement, tileElement, tileName } from "/tiles.js";

export const PLAYERS = ["甲", "乙", "丙", "丁"];
export const WINDS = ["東", "南", "西", "北"];
// 甲固定在下方，下家在右手邊
export const PLACES = ["bottom", "right", "top", "left"];

export function node(tag, props = {}, ...children) {
  const { data, attrs, ...rest } = props;
  const element = Object.assign(document.createElement(tag), rest);
  Object.assign(element.dataset, data);
  Object.entries(attrs ?? {}).forEach(([key, value]) => element.setAttribute(key, value));
  element.append(...children.filter((child) => child != null));
  return element;
}

export const signed = (points) => (points > 0 ? `+${points}` : `${points}`).replace("-", "−");
export const tone = (points) => (points > 0 ? "gain" : points < 0 ? "loss" : "");
export const pointsCell = (points) => node("td", { className: `num ${tone(points)}`, textContent: signed(points) });

export async function request(path, body) {
  const options = body && {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  };
  const response = await fetch(path, options);
  const data = await response.json();
  if (!response.ok) throw new Error(data.error);
  return data;
}

/** 剛吃碰完，手上有當下不能打的牌。 */
export const isBlocked = (seat) => seat.forbidden.some((tile) => seat.hand.includes(tile));
export const windOf = (seat, dealer) => WINDS[(seat - dealer + 4) % 4];
export const handTitle = ({ round_wind, dealer, streak }) =>
  `${WINDS[round_wind]}風圈 ${PLAYERS[dealer]}莊${streak ? ` 連${streak}` : ""}`;

/**
 * hand: 這局的莊家、連莊與開局點數；result: 結束時的結果，進行中為 null。
 * name: 顯示的名字；pick: 把自己的牌換成可點的按鈕，不可點時回傳 undefined。
 */
export function drawSeat(element, seat, frame, { hand, result, name = PLAYERS[seat], pick = () => undefined }) {
  const view = frame.seats[seat];
  const score = (result?.scores_after ?? hand.scores_before)[seat];
  const change = result?.payments[seat] ?? 0;
  const won = result?.winner === seat;
  // 胡別人的牌時，那張牌不在手牌裡，另外補上
  const extra = won && result.outcome !== "自摸" ? result.tile : null;
  element.classList.toggle("acting", frame.actor === seat || won);
  element.replaceChildren(
    node("div", { className: "who" },
      node("strong", { textContent: name }),
      node("span", { textContent: `${windOf(seat, hand.dealer)}家` }),
      seat === hand.dealer ? node("span", { className: "badge", textContent: hand.streak ? `莊 連${hand.streak}` : "莊" }) : null,
      view.locked ? node("span", { className: "badge", textContent: "過水" }) : null,
      node("span", { className: "score", textContent: `${signed(score)} 點`.replace("+", "") + (change ? `（${signed(change)}）` : "") }),
      view.waits.length
        ? node("span", { className: "waits" }, "聽", ...view.waits.map((tile) => tileElement(tile)))
        : null,
    ),
    node("div", { className: "tiles" },
      node("span", { className: "group" },
        ...Array.from({ length: view.hidden }, backElement),
        ...view.hand.map((tile) => pick(tile) ?? tileElement(tile, view.forbidden.includes(tile) && "blocked")),
        view.drawn != null ? pick(view.drawn, "drawn") ?? tileElement(view.drawn, "drawn") : null,
        extra != null ? tileElement(extra, "drawn", "won") : null,
      ),
      ...view.melds.map((meld) => node("span", { className: "group meld", data: { kind: meld.kind } },
        ...(meld.tiles.length
          ? meld.tiles.map((tile) => tileElement(tile, meld.concealed && "covered"))
          : Array.from({ length: 4 }, backElement)))),
      view.flowers.length
        ? node("span", { className: "group flowers" }, ...view.flowers.map((tile) => tileElement(tile)))
        : null,
    ),
    isBlocked(view)
      ? node("div", { className: "hint", textContent: `剛吃碰，這次不能打 ${view.forbidden.map(tileName).join("、")}` })
      : "",
  );
}

export function drawRiver(element, seat, frame) {
  const latest = frame.discards.length - 1;
  element.replaceChildren(...frame.discards.flatMap((discard, index) =>
    discard.seat === seat
      ? [tileElement(discard.tile, discard.claimed && "claimed", index === latest && "latest")]
      : []));
}

/** 把結算寫進 element。 */
export function drawResult(element, r, { dealer, streak }) {
  const abort = r.match_aborted
    ? node("p", { textContent: "連莊超過 20 次，這一將中止，資料不列入訓練。" })
    : null;
  if (r.winner === null) {
    element.replaceChildren(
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
  element.replaceChildren(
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
