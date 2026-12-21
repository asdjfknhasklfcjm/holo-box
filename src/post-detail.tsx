import { publisherOf, uiLabels, tr, locale } from "./i18n/language";
import { useEffect, useRef, useState, type ReactNode } from "react";
import { createPortal } from "react-dom";
import { ArrowUpRight, Play, X } from "lucide-react";
import type { Activity, Member } from "./types";
import { TweetTranslationActions, useTweetTranslation } from "./tweet-translation";
import "./fan.css";

export function SideSheet({ name, close, children }: { name: string; close: () => void; children: ReactNode }) {
  const dialog = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const el = dialog.current!;
    el.showModal();
    return () => el.close();
  }, []);
  return createPortal(
    <dialog
      ref={dialog}
      className="fan-dialog"
      aria-label={name}
      onCancel={close}
      onClick={(e) => {
        if (e.target === e.currentTarget) close();
      }}
    >
      <div className="fan-sheet">
        <header className="fan-bar">
          <strong>{name}</strong>
          <button autoFocus className="icon-button" onClick={close} aria-label={tr("关闭侧栏")}>
            <X size={17} />
          </button>
        </header>
        {children}
      </div>
    </dialog>,
    document.body,
  );
}

function Photo({ item }: { item: Activity }) {
  const [failed, fail] = useState(false);
  if (!item.thumbnail || failed) return null;
  return (
    <img
      className="fan-post-image"
      src={item.thumbnail}
      referrerPolicy="no-referrer"
      onError={() => fail(true)}
      alt={item.kind === "post" || item.kind === "dynamic" ? tr("原帖配图") : tr("视频封面")}
    />
  );
}

export function PostBody({ item, state }: { item: Activity; state?: ReturnType<typeof useTweetTranslation> }) {
  const own = useTweetTranslation(item);
  const translation = state ?? own;
  return (
    <>
      <p className="fan-copy">{item.summary || item.title}</p>
      {translation.showTranslation && <p className="fan-translation">{translation.text}</p>}
      <TweetTranslationActions state={translation} />
      <Photo item={item} />
    </>
  );
}

const platforms = uiLabels({ x: "X", youtube: "YouTube", bilibili: "B 站" });
export function ActivitySheet({
  item,
  name,
  member,
  open,
  close,
  play,
  children,
  translation,
}: {
  item: Activity;
  name: string;
  member?: Member;
  open: () => void;
  close: () => void;
  play?: () => void;
  children?: ReactNode;
  translation?: ReturnType<typeof useTweetTranslation>;
}) {
  const post = item.kind === "post" || item.kind === "dynamic";
  const date =
    item.dateUnknown || !item.publishedAt
      ? tr("时间待确认")
      : new Date(item.publishedAt * 1000).toLocaleString(locale, { hour12: false });
  return (
    <SideSheet name={name} close={close}>
      <div className="sheet-identity">
        {member?.avatar && (
          <img
            src={member.avatar}
            alt=""
            referrerPolicy="no-referrer"
            onError={(e) => {
              e.currentTarget.hidden = true;
            }}
          />
        )}
        <div>
          <strong>{publisherOf(item) || member?.name}</strong>
          <small>
            {platforms[item.platform]} · {date}
          </small>
        </div>
      </div>
      {post ? (
        <PostBody item={item} state={translation} />
      ) : (
        <>
          <Photo item={item} />
          <h2>{item.title}</h2>
          {item.summary && item.summary !== item.title && <p className="fan-copy">{item.summary}</p>}
        </>
      )}
      <div className="fan-actions">
        {play && (
          <button className="primary" onClick={play}>
            <Play size={14} />
            {tr("打开播放器")}
          </button>
        )}
        <button className={play ? "secondary" : "primary"} onClick={open}>
          {tr("在")} {platforms[item.platform]} {tr("查看")}
          <ArrowUpRight size={14} />
        </button>
      </div>
      {children}
    </SideSheet>
  );
}
