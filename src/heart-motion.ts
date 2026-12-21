// Normalized time and geometry from design/heart-motion, A14 and B03.
// The trial's 44-unit stage maps to a 33px button containing an 18px heart.
const part = (t: number, start: number, end: number) =>
  Math.min(1, Math.max(0, (t - start) / (end - start)));
const smooth = (t: number, start: number, end: number) => {
  const u = part(t, start, end);
  return u * u * (3 - 2 * u);
};
const beats = {
  on: [[0,1], [.15,.75], [.38,1.28], [.59,.96], [.74,1.06], [1,1]],
  off: [[0,1], [.16,1.15], [.52,.69], [.76,1.06], [1,1]],
};

export function heartFrame(on: boolean, t: number) {
  const points = on ? beats.on : beats.off;
  let scale = 1;
  for (let i = 1; i < points.length; i++) {
    const [end, b] = points[i];
    if (t > end) continue;
    const [start, a] = points[i-1];
    scale = a + (b - a) * smooth(t, start, end);
    break;
  }
  return {
    scale,
    fill: on ? smooth(t, .09, .29) : 1 - smooth(t, .07, .65),
    background: on ? smooth(t, 0, .52) : 1 - smooth(t, .05, .86),
  };
}

export function starFrame(i: number, t: number) {
  const u = part(t, .11 + i%3 * .065, .83 + i%3 * .085);
  const angle = i * Math.PI * 2 / 7 - Math.PI / 2;
  const radius = .75 * (9 + (1 - (1-u)**3) * (i%2 ? 10 : 13));
  return {
    x: Math.cos(angle) * radius,
    y: Math.sin(angle) * radius,
    scale: u === 1 ? 0 : (i%2 ? .53 : .8) * Math.sin(Math.PI*u),
    rotation: u * 42 - 20,
  };
}

export const heartDuration = (on: boolean) => on ? 510 : 350;
