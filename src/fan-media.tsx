import { tr } from "./i18n/language";
import { useState } from "react";
import { Film, Heart, MessageCircle, Play } from "lucide-react";
import type { Activity, Member } from "./types";
import type { Work } from "./fan-model";

export function FanCover({
  item,
  id = item?.id,
  label = "",
  portrait,
}: {
  item?: Activity;
  id?: string;
  label?: string;
  portrait?: Member;
}) {
  const [failed, bad] = useState<string[]>([]);
  const video = /^youtube:([\w-]{11})$/.exec(id ?? "")?.[1];
  const src = [
    item?.thumbnail,
    video && `https://i.ytimg.com/vi/${video}/mqdefault.jpg`,
    portrait?.avatar,
  ].find((url) => url && !failed.includes(url));
  return (
    <span className="fan-cover">
      {src ? (
        <img
          loading="lazy"
          src={src}
          referrerPolicy="no-referrer"
          decoding="async"
          onError={() => bad((prev) => [...prev, src])}
          alt={label ? label + tr("封面") : ""}
        />
      ) : item?.kind === "post" ? (
        <MessageCircle />
      ) : label ? (
        <Film />
      ) : (
        <Play />
      )}
      {label && <i>{label}</i>}
    </span>
  );
}

export function orderedMembers(w: Work, members: Map<string, Member>, favorites: string[]) {
  const direct = w.members.flatMap((id) => members.get(id) ?? []);
  return direct.sort((a, b) => Number(favorites.includes(b.id)) - Number(favorites.includes(a.id)));
}

export function Cast({ people, favorites }: { people: Member[]; favorites: string[] }) {
  return (
    <span className="fan-cast">
      {people.map((person) => {
        const fav = favorites.includes(person.id);
        return (
          <span className={fav ? "cast-fav" : ""} key={person.id} title={person.name + (fav ? tr(" · 我推") : "")}>
            <span className="fan-face">
              {person.name.slice(0, 1)}
              {person.avatar && (
                <img
                  loading="lazy"
                  src={person.avatar}
                  alt=""
                  referrerPolicy="no-referrer"
                  onError={(e) => {
                    e.currentTarget.hidden = true;
                  }}
                />
              )}
            </span>
            <span>
              {fav && <Heart size={10} fill="currentColor" aria-label={tr("我推")} />}
              {person.name}
            </span>
          </span>
        );
      })}
    </span>
  );
}

export function PostBackdrop({ people }: { people: Member[] }) {
  const [failed, bad] = useState<string[]>([]);
  const shown = people.filter((m) => m.avatar && !failed.includes(m.avatar)).slice(0, 2);
  if (!shown.length) return null;
  return (
    <span className="fan-post-backdrop" aria-hidden="true">
      {shown.map((person) => (
        <img
          key={person.id}
          loading="lazy"
          referrerPolicy="no-referrer"
          src={person.avatar}
          alt=""
          onError={() => bad((prev) => [...prev, person.avatar])}
        />
      ))}
    </span>
  );
}
