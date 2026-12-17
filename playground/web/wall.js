// 把一桌畫成縮圖。座標以 320×250 的桌面計算，再縮放到實際大小。
import { face } from "/tiles.js";

const WIDTH = 320, HEIGHT = 250;
const TILE = 12, TALL = 16;
const FACE_PIXELS = 11; // 牌寬小於這個像素數時看不清牌面，改用花色色塊
export const SUITS = [["萬", "#c4564e"], ["筒", "#3f78bd"], ["索", "#3b9160"], ["字", "#8a8178"]];
const COLORS = { felt: "#24503f", line: "#3b6b58", tile: "#fdfbf4", taken: "#5d7f71", mark: "#f2b632", text: "#f1f5f2", soft: "#b9ccc2" };
const PLAYERS = ["甲", "乙", "丙", "丁"];

const suitColor = (tile) => SUITS[Math.min(3, Math.floor(tile / 9))][1];

/** 先把牌面轉成圖片；載入完成後才畫得出牌面。 */
const faces = Array.from({ length: 42 }, (_, tile) => {
  const image = new Image();
  const body = face(tile).replaceAll("<text ", '<text font-family="DFKai-SB, BiauKai, Microsoft JhengHei, serif" ');
  image.src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(
    `<svg xmlns="http://www.w3.org/2000/svg" width="90" height="120" viewBox="0 0 30 40">${body}</svg>`)}`;
  return image;
});
export const facesReady = Promise.all(faces.map((image) => image.decode()));

function drawTile(g, tile, x, y, detailed, { taken = false, latest = false } = {}) {
  const color = taken ? COLORS.taken : detailed ? COLORS.tile : suitColor(tile);
  g.fillStyle = color;
  g.fillRect(x + 0.5, y + 0.5, TILE - 1, TALL - 1);
  if (detailed && !taken) g.drawImage(faces[tile], x + 0.5, y + 0.5, TILE - 1, TALL - 1);
  if (latest) {
    g.strokeStyle = COLORS.mark;
    g.lineWidth = 2;
    g.strokeRect(x, y, TILE, TALL);
  }
}

/** 一家的手牌與吃碰，沿著桌邊排成一列；turn 是順時針旋轉的四分之一圈數。 */
function drawHand(g, hand, melds, turn, detailed, won) {
  const groups = [hand, ...melds];
  const gap = 5;
  const length = groups.reduce((sum, group) => sum + group.length * TILE, 0) + gap * melds.length;
  const side = turn % 2 ? HEIGHT : WIDTH;
  const depth = turn % 2 ? WIDTH : HEIGHT;
  const scale = Math.min(1, (side - 42) / length);
  g.save();
  g.translate(WIDTH / 2, HEIGHT / 2);
  g.rotate(turn * Math.PI / 2);
  g.translate(0, depth / 2 - 3);
  g.scale(scale, scale);
  if (won) {
    g.fillStyle = COLORS.mark;
    g.fillRect(-length / 2 - 3, -TALL - 3, length + 6, TALL + 6);
  }
  let x = -length / 2;
  for (const group of groups) {
    for (const tile of group) {
      drawTile(g, tile, x, -TALL, detailed);
      x += TILE;
    }
    x += gap;
  }
  g.restore();
}

// 各家捨牌區：左上角位置與每列張數；依甲乙丙丁
const RIVERS = [
  { x: 106, y: 152, columns: 9 }, { x: 214, y: 90, columns: 7 },
  { x: 106, y: 34, columns: 9 }, { x: 22, y: 90, columns: 7 },
];
const CENTER = { x: 114, y: 100, width: 92, height: 50 };

function drawRivers(g, discards, detailed) {
  const counts = [0, 0, 0, 0];
  discards.forEach(([seat, tile, taken], index) => {
    const { x, y, columns } = RIVERS[seat];
    const at = counts[seat]++;
    const row = Math.floor(at / columns);
    const latest = index === discards.length - 1;
    drawTile(g, tile, x + (at % columns) * TILE, y + row * TALL, detailed, { taken, latest });
  });
}

function drawCenter(g, table) {
  const { x, y, width, height } = CENTER;
  g.strokeStyle = COLORS.line;
  g.lineWidth = 1;
  g.strokeRect(x, y, width, height);
  g.textAlign = "center";
  g.fillStyle = COLORS.text;
  g.font = '700 22px "Microsoft JhengHei UI", sans-serif';
  g.fillText(table.done ? "打完" : table.draws_left, x + width / 2, y + 24);
  g.fillStyle = COLORS.soft;
  g.font = '15px "Microsoft JhengHei UI", sans-serif';
  g.fillText(`${PLAYERS[table.dealer]}莊${table.streak ? `連${table.streak}` : ""}`, x + width / 2, y + 43);
}

export function drawTable(canvas, table) {
  const ratio = window.devicePixelRatio || 1;
  const width = Math.round(canvas.clientWidth * ratio);
  if (!width) return;
  const height = Math.round(width * HEIGHT / WIDTH);
  if (canvas.width !== width || canvas.height !== height) Object.assign(canvas, { width, height });
  const scale = width / WIDTH;
  const detailed = TILE * scale >= FACE_PIXELS;
  const g = canvas.getContext("2d");
  g.setTransform(scale, 0, 0, scale, 0, 0);
  g.globalAlpha = 1;
  g.fillStyle = COLORS.felt;
  g.fillRect(0, 0, WIDTH, HEIGHT);
  g.globalAlpha = table.done ? 0.55 : 1;
  drawRivers(g, table.discards, detailed);
  drawCenter(g, table);
  table.hands.forEach((hand, seat) => {
    // 甲在下方，下家在右手邊
    const turn = (4 - seat) % 4;
    drawHand(g, hand, table.melds[seat], turn, detailed, table.done && table.last?.winner === seat);
  });
}
