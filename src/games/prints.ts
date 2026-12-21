import type { Card } from "./cards";

// Rankings often identify a talent, not a particular printing. Only accept an exact
// name (or an explicit alias); never use a fuzzy substring to guess a member.
const aliases: Record<string, string> = {
  蕾涅: "帕沃莉娅·蕾涅",
  伊欧菲: "艾拉妮·伊欧菲芙汀",
  奥莉: "克蕾西·奥莉",
  阿妮娅: "阿妮娅·梅尔菲莎",
  克萝耶: "沙花叉克萝耶",
  永远: "常暗永远",
  琪亚拉: "小鸟游琪亚拉",
  昴: "大空昴",
  玛琳: "宝钟玛琳",
  彗星: "星街彗星",
};
const key = (s: string) =>
  s
    .normalize("NFKC")
    .toLowerCase()
    .replace(/[\s·・]/g, "");
export function printIndex(cards: Card[]) {
  const numbers = new Map<string, Card>();
  const oshi = new Map<string, Card>();
  const member = new Map<string, Card>();
  const rank = (c: Card) =>
    Number(c.level === "2nd") * 2 +
    Number(["OSR", "OC", "RR", "R", "C", "U", "SD", "C★"].includes(c.rare || ""));
  const add = (map: Map<string, Card>, name: string, c: Card) => {
    const old = map.get(name);
    if (!old || rank(c) > rank(old)) map.set(name, c);
  };
  for (const c of cards) {
    if (!c.no || c.no === "null") continue;
    add(numbers, c.no, c);
    if (!c.img) continue;
    const map = c.type === "推卡" ? oshi : c.type === "成员" || c.type === "Buzz成员" ? member : null;
    if (map) for (const n of [c.cn, c.name, c.jp, c.en]) if (n) add(map, key(n), c);
  }
  const illustrations = (name: string, combo: boolean) => {
    const parts = combo ? name.replace(/（[^）]*推）|单人$/g, "").split(/\s*[×+＆&]\s*/) : [name];
    return parts
      .flatMap((part) => {
        const n = key(aliases[part] || part);
        const c = numbers.get(part) || (combo ? member : oshi).get(n);
        return c ? [c] : [];
      })
      .slice(0, 3);
  };
  return { numbers, illustrations };
}
