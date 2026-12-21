import {tr} from "./i18n/language.ts";
import type { Member } from "./types";
import dates from "./calendar-dates.json" with { type: "json" };

interface TalentDates {
  name?: string;
  avatar?: string;
  birthday?: string;
  debutDate: string;
  debutSource?: string;
}

export interface Anniversary {
  memberId: string;
  name: string;
  kind: "birthday" | "debut";
  date: string;
  profile: string;
  favorite: boolean;
}

export const dateRecords: Record<string, TalentDates> = dates;

export function anniversaries(members: Member[], favorites: string[], year: number, februaryEnds: number) {
  const membersById = new Map(members.map((member) => [member.id, member]));
  const favoriteIds = new Set(favorites);
  const byDay = new Map<string, Anniversary[]>();
  for (const [memberId, record] of Object.entries(dateRecords)) {
    const member = membersById.get(memberId);
    const name = member?.name ?? (record.name && tr(record.name));
    if (!name) continue;
    const profile = member?.profile ?? `https://hololive.hololivepro.com/en/talents/${memberId}/`;
    const add = (kind: Anniversary["kind"], date: string, source: string) => {
      const monthDay = date.slice(-5);
      // Keep the official date visible in the details when February has no 29th.
      const day = monthDay === "02-29" ? `02-${februaryEnds}` : monthDay;
      const event = { memberId, name, kind, date, profile: source, favorite: favoriteIds.has(memberId) };
      const events = byDay.get(day);
      if (events) events.push(event);
      else byDay.set(day, [event]);
    };
    if (record.birthday) add("birthday", record.birthday, profile);
    if (year >= Number(record.debutDate.slice(0, 4))) {
      add("debut", record.debutDate, record.debutSource ?? profile);
    }
  }
  for (const events of byDay.values()) {
    events.sort((a, b) => Number(b.favorite) - Number(a.favorite));
  }
  return byDay;
}

export function nearbyDates(now: number, members: Member[], favorites: string[]) {
  const today = new Date(now * 1000);
  const days: (Anniversary & { day: string })[] = [];
  let year = 0;
  let byDay = new Map<string, Anniversary[]>();
  for (let offset = -3; offset <= 7; offset++) {
    const d = new Date(today.getFullYear(), today.getMonth(), today.getDate() + offset);
    if (d.getFullYear() !== year) {
      year = d.getFullYear();
      byDay = anniversaries(members, favorites, year, new Date(year, 2, 0).getDate());
    }
    const day = String(d.getMonth() + 1).padStart(2, "0") + "-" + String(d.getDate()).padStart(2, "0");
    for (const event of byDay.get(day) ?? []) days.push({ ...event, day });
  }
  return days;
}
