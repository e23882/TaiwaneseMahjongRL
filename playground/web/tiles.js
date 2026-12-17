// 牌面。編碼與引擎相同：0–8 萬、9–17 筒、18–26 索、27–33 東南西北中發白、34–41 花。
const NUMBERS = "一二三四五六七八九";
const HONORS = "東南西北中發白";
const FLOWERS = "春夏秋冬梅蘭竹菊";
const RED = "#b3261e", GREEN = "#1b6e3c", BLUE = "#1d4f91", INK = "#22262b";

export function tileName(tile) {
  if (tile < 27) return (tile % 9) + 1 + "萬筒索"[Math.floor(tile / 9)];
  return tile < 34 ? HONORS[tile - 27] : FLOWERS[tile - 34];
}

const DOTS = [
  [[15, 20]],
  [[15, 11], [15, 29]],
  [[8, 9], [15, 20], [22, 31]],
  [[9, 11], [21, 11], [9, 29], [21, 29]],
  [[8, 10], [22, 10], [15, 20], [8, 30], [22, 30]],
  [[9, 9], [21, 9], [9, 20], [21, 20], [9, 31], [21, 31]],
  [[7, 6], [15, 9.5], [23, 13], [10, 22], [20, 22], [10, 33], [20, 33]],
  [[10, 6.5], [20, 6.5], [10, 15.5], [20, 15.5], [10, 24.5], [20, 24.5], [10, 33.5], [20, 33.5]],
  [[7, 8], [15, 8], [23, 8], [7, 20], [15, 20], [23, 20], [7, 32], [15, 32], [23, 32]],
];
// 每列的竹子數，由上到下
const STICKS = [[1], [1, 1], [1, 2], [2, 2], [2, 1, 2], [3, 3], [1, 3, 3], [4, 4], [3, 3, 3]];

function dots(rank) {
  const radius = [9, 5.5, 4.6, 4.8, 4.3, 4.3, 3.6, 3.7, 3.7][rank];
  const colors = [RED, GREEN, BLUE];
  return DOTS[rank].map(([x, y], i) => {
    const color = rank === 0 ? RED : rank === 6 ? (i < 3 ? GREEN : RED) : colors[(i + rank) % 3];
    return `<circle cx="${x}" cy="${y}" r="${radius}" fill="${color}"/>` +
      `<circle cx="${x}" cy="${y}" r="${radius * 0.45}" fill="#fdfbf4"/>`;
  }).join("");
}

function sticks(rank) {
  const rows = STICKS[rank];
  const height = 34 / rows.length - 2.5;
  return rows.map((count, row) => {
    const y = 3 + row * (34 / rows.length) + 1.2;
    return Array.from({ length: count }, (_, i) => {
      const x = 15 + (i - (count - 1) / 2) * (count === 4 ? 6.4 : 8);
      const red = rank === 0 || (count === 1 && rank !== 1) || (rank === 8 && i === 1);
      const color = red ? RED : GREEN;
      return `<rect x="${x - 2}" y="${y}" width="4" height="${height}" rx="2" fill="${color}"/>` +
        `<rect x="${x - 2}" y="${y + height / 2 - 0.6}" width="4" height="1.2" fill="#fdfbf4"/>`;
    }).join("");
  }).join("");
}

const text = (char, y, size, color) =>
  `<text x="15" y="${y}" font-size="${size}" fill="${color}" text-anchor="middle" font-weight="700">${char}</text>`;

/** 牌面的 SVG 內容，畫布為 30×40。 */
export function face(tile) {
  const rank = tile % 9;
  if (tile < 9) return text(NUMBERS[rank], 17, 15, INK) + text("萬", 35, 15, RED);
  if (tile < 18) return dots(rank);
  if (tile < 27) return sticks(rank);
  if (tile === 33) return `<rect x="6" y="8" width="18" height="24" rx="2" fill="none" stroke="${BLUE}" stroke-width="2.5"/>`;
  if (tile < 34) return text(HONORS[tile - 27], 28, 22, { 31: RED, 32: GREEN }[tile] ?? INK);
  const index = tile - 34;
  return text(FLOWERS[index], 30, 18, index < 4 ? RED : BLUE) +
    `<text x="5" y="11" font-size="10" fill="${INK}">${index % 4 + 1}</text>`;
}

/** 建立一張牌；marks 是額外的樣式名稱。 */
export function tileElement(tile, ...marks) {
  const element = document.createElement("span");
  element.className = ["tile", ...marks.filter(Boolean)].join(" ");
  element.setAttribute("role", "img");
  element.setAttribute("aria-label", tileName(tile));
  element.title = tileName(tile);
  element.innerHTML = `<svg viewBox="0 0 30 40" aria-hidden="true">${face(tile)}</svg>`;
  return element;
}

/** 看不到牌面的牌。 */
export function backElement() {
  const element = document.createElement("span");
  element.className = "tile back";
  element.setAttribute("role", "img");
  element.setAttribute("aria-label", "蓋著的牌");
  return element;
}
