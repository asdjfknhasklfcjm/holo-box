// E3 in design/filter-motion. The leading and trailing edges travel independently.
export const filterDuration = 330;
const clamp = (n: number) => Math.min(1, Math.max(0, n));
const smooth = (n: number) => { const t = clamp(n); return t * t * (3 - 2 * t) };
const mix = (a: number, b: number, t: number) => a + (b - a) * t;
type Box = { left: number; top: number; width: number; height: number };

export function stretchFrame(start: Box, end: Box, time: number) {
  const t = clamp(time);
  const front = 1 - (1 - clamp(t / .77)) ** 3;
  const back = smooth((t - .09) / .91);
  const rightward = end.left + end.width / 2 > start.left + start.width / 2;
  // Wrapped rows and mid-flight reversals can have overlapping endpoints.
  // Move the whole pill in those cases instead of folding one edge over the other.
  const wrapped = Math.abs(end.top - start.top) > Math.min(start.height, end.height) / 2;
  const left = mix(start.left, end.left, wrapped ? smooth(t) : rightward ? back : front);
  const right = mix(start.left + start.width, end.left + end.width, wrapped ? smooth(t) : rightward ? front : back);
  const pulse = Math.sin(Math.PI * t);
  const height = mix(start.height, end.height, smooth(t)) * (1 - .1 * pulse);
  const center = mix(start.top + start.height / 2, end.top + end.height / 2, smooth(t));
  return { left, top: center - height / 2, width: right - left, height, radius: 8 + 5 * pulse };
}

export function columnDelay(box: Box, frame: Box, direction: number) {
  const x = (box.left + box.width / 2 - frame.left) / frame.width;
  const order = box.width > frame.width * .9
    ? (box.top - frame.top) / Math.max(1, frame.height - 60)
    : direction > 0 ? x : 1 - x;
  return filterDuration * (.07 + .42 * clamp(order));
}
