import type { Palette } from "./palettes";

function rgb(hex: string) {
  return [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16));
}

function mix(base: string, tint: string, amount: number) {
  const other = rgb(tint);
  return "#" + rgb(base).map((v, i) =>
    Math.round(v + (other[i] - v) * amount).toString(16).padStart(2, "0")).join("");
}

function luminance(color: string) {
  const [r,g,b] = rgb(color).map(n => n / 255).map(n => n <= .04045 ? n / 12.92 : ((n + .055) / 1.055) ** 2.4);
  return .2126*r + .7152*g + .0722*b;
}

export function contrast(a: string, b: string) {
  const x = luminance(a) + .05, y = luminance(b) + .05;
  return Math.max(x, y) / Math.min(x, y);
}

// Only adjust the rendered foreground. The four paint samples always stay intact.
function readable(color: string, toward: string, surface: string, ratio: number) {
  let result = color;
  for (let step = 1; step <= 40 && contrast(result, surface) < ratio; step++) {
    result = mix(color, toward, step / 40);
  }
  return result;
}

export function themeColors([, main, light, ink, detail]: Palette, dark: boolean) {
  const tint = mix(main, light, .4);
  const paper = dark ? mix("#191a20", ink, .25) : "#ffffff";
  const soft = mix(paper, main, dark ? .18 : .13);
  const foreground = dark ? "#ffffff" : "#090b12";
  const bg = dark ? mix("#0e1015", ink, .19) : mix("#f8f8fa", tint, .055);
  const sidebar = dark ? mix(bg, main, .042) : mix("#ffffff", light, .13);
  const hover = mix(paper, tint, dark ? .09 : .072);
  const input = mix(paper, ink, dark ? .15 : .03);
  const worst = [bg, sidebar, paper, soft, hover, input].sort((a,b) =>
    contrast(foreground, a) - contrast(foreground, b))[0];
  const accent = readable(main, foreground, worst, 4.65);
  const action = readable(main, "#0c1020", "#ffffff", 4.65);
  // Rose is normally the calendar's favourite marker. Use teal for warm themes.
  const [r,g,b] = rgb(main);
  const rose = r > g + 24 && r >= b - 26;
  return {
    bg, sidebar, panel: paper, hover, input, accent, "accent-soft": soft,
    text: dark ? mix("#ffffff", light, .13) : mix("#181921", ink, .42),
    muted: readable(mix(paper, dark ? mix("#e3e4ef", light, .32) : mix("#2e2d39", ink, .53), .63), foreground, worst, 4.65),
    line: mix(paper, dark ? light : ink, dark ? .14 : .13),
    action, "action-hover": mix(action, "#060816", .15),
    detail: readable(detail, foreground, worst, 4.65),
    "calendar-heart": rose ? (dark ? "#70dfd3" : "#08766d") : (dark ? "#ffaccd" : "#ab3267"),
    "calendar-ring": rose ? (dark ? "#47cdbd" : "#29a798") : (dark ? "#f08db9" : "#dc6b9b"),
  };
}

export const paletteKey = "hb-member-palette";
