import "./boot-state";
import {DevicePulse} from "./device-link";
import {UpdateNotice} from "./updates";
import {errorText} from "./i18n/errors.ts";
import { publisherOf, uiLabels, tr, locale } from "./i18n/language";
import {bootLanguage, LanguagePicker, useLanguage} from "./i18n/picker";
import {activateLanguage, initialLanguage, localizedSnapshot} from "./i18n/language";
import { ActivitySheet } from "./post-detail";
import { MotionBookmark } from "./motion-bookmark";
import { MemberHeart } from "./member-heart";
import { rotateOnOpen } from "./palette-picker";
import { FilterTabs } from "./filter-tabs";
import anniversaries from "./calendar-dates.json";
import { Preferences, desktop, startupView, appearance, type Group } from "./preferences";
import {HistorySearch,memberSearch} from "./history";
import { scopedSources, usePage, remember, lastTab, keepPosition, recoverPosition } from "./browse";
import { useSidebarMotion } from "./sidebar-motion";
import { BackToTop, BatchTail } from "./batch-tail";
import { shortBatch, shortBatchSize, shortRotationSeconds } from "./short-batches";
import {FanPage,type FanTarget} from "./fan";
import { Clapperboard } from "lucide-react";
import { Gallery } from "./gallery";
import { BlackBox } from "./black-box";
import { restoreInterface } from "./interface-settings";
import { Component, StrictMode, useEffectEvent, useLayoutEffect, useCallback, useEffect, useMemo, useRef, useState } from "react";
import type { ReactNode } from "react";
import { ViewTabs } from "./view-tabs";
import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "./i18n/external";
import {
  Archive, Images, ArrowRight, ArrowUpRight, Bell, Bookmark, CalendarClock, CalendarDays,
  ChevronDown, Clock3, Film, Heart, LayoutGrid, List, ListChecks, MessageCircle, PanelsTopLeft, Plus, Play,
  Radio, RefreshCw, RotateCcw, Search, Settings2, SlidersHorizontal, Smartphone, Tv, Users, WifiOff, X as Close,
} from "lucide-react";
import { Wordmark } from "./wordmark";
import appIcon from "../src-tauri/icons/icon.png";
import type { Activity, FeedPage, Filters, Member, Platform, Settings, Snapshot, Source, View } from "./types";
import { ConfirmDelete, reminderSummary, followedInbox, FollowView, isMedia, MaterialMenu, MaterialsView, useWorkbench, WorkbenchProvider } from "./workbench";
import { TweetTranslationActions, useTweetTranslation } from "./tweet-translation";
import { CalendarView, LiveFollowButton, type LiveControls } from "./calendar";
import { ProjectSources, ProjectsView, ProjectSummary, useCalendarProjects, useProjects } from "./projects";
import type { ProjectTarget } from "./projects";
import "./styles.css";
import "./experience.css";
import { HandNav, HandFilters } from "./handset";
import { PortablePlayer } from "./portable-player";
import { initDevice, isMac, isMobile, isWindows, useDeviceBack, useHandset, usePhoneScope } from "./device";
import "./handset.css";
import "./handset-content.css";

const platforms: Record<Platform, string> = uiLabels({ x: "X", youtube: "YouTube", bilibili: "B 站" });
const kinds = uiLabels({ post: "推文", dynamic: "图文动态", video: "视频投稿", short: "Shorts", live: "直播" });
const views = {
  all: { title: "活动总览", icon: LayoutGrid },
  favorites: { title: "我推", icon: Heart },
  live: { title: "直播", icon: Radio },
  replays: { title: "直播", icon: Film },
  tweets: { title: "推文", icon: MessageCircle },
  dynamics: { title: "推文", icon: PanelsTopLeft },
  videos: { title: "视频", icon: Film },
  shorts: { title: "视频", icon: Smartphone },
  fan: {title:"二创",icon:Clapperboard},
  bookmarks: { title: "收藏", icon: Bookmark },
  materials: { title: "素材待办", icon: ListChecks },
  members: { title: "成员", icon: Users },
  calendar: { title: "日历", icon: CalendarDays },
  projects: { title: "企划", icon: CalendarClock },
  settings: { title: "设置", icon: Settings2 },
  blackBox: { title: "小黑盒", icon: Archive },
};
const defaultFilters: Filters = { platform: "all", kind: "all", member: "all", role: "all", favoritesOnly: false };
const platformOptions = Object.entries(platforms) as Array<[Platform, string]>;
const platformKinds: Record<Platform, Activity["kind"][]> = {
  x: ["post"],
  youtube: ["video", "short", "live"],
  bilibili: ["dynamic", "video", "live"],
};
const pageKinds: Partial<Record<FeedPage, Activity["kind"][]>> = {
  live: ["live"], replays: ["live"], tweets: ["post"], dynamics: ["dynamic"], videos: ["video"], shorts: ["short"],
};
const sourceOptions: Record<Platform, string[]> = {
  x: ["official"],
  youtube: ["official", "creator"],
  bilibili: ["official", "creator", "fan"],
};
const roleNames: Record<string, string> = uiLabels({ official: "官方账号", creator: "自订主播", fan: "字幕组" });
const feedSectionNames: Record<FeedPage, string> = uiLabels({
  all: "近期动态", favorites: "近期动态", live: "状态待确认", replays: "直播录播", tweets: "近期推文", dynamics: "近期 B 站动态", videos: "近期投稿", shorts: "Shorts",
});

function filterOptions(view: FeedPage, platform: string) {
  const page = pageKinds[view];
  const allowedPlatforms = platformOptions.filter(([key]) => !page || platformKinds[key].some(kind => page.includes(kind)));
  const selected = allowedPlatforms.find(([key]) => key === platform)?.[0];
  const applicable = selected ? [selected] : allowedPlatforms.map(([key]) => key);
  const allowedKinds = (Object.keys(kinds) as Activity["kind"][]).filter(kind =>
    (!page || page.includes(kind)) && applicable.some(key => platformKinds[key].includes(kind)));
  const allowedRoles = Object.keys(roleNames).filter(role => applicable.some(key => sourceOptions[key].includes(role)));
  return { page, allowedPlatforms, selected, allowedKinds, allowedRoles };
}

function normalizeFilters(view: FeedPage, filters: Filters): Filters {
  const options = filterOptions(view, filters.platform);
  return {
    ...filters,
    platform: options.selected ?? (options.allowedPlatforms.length === 1 ? options.allowedPlatforms[0][0] : "all"),
    kind: options.page && options.allowedKinds.length === 1 ? options.allowedKinds[0]
      : options.allowedKinds.some(kind => kind === filters.kind) ? filters.kind : "all",
    role: options.allowedRoles.includes(filters.role) ? filters.role : "all",
  };
}
const sourceLabels: Record<string, string> = uiLabels({
  x: "X 推文", youtube: "YouTube 投稿", schedule: "YouTube 直播",
  biliVideo: "B 站投稿", biliLive: "B 站开播", biliDynamic: "B 站图文", biliCollection: "B 站录播合集",
});

const timestamp = (value: number) => new Date(value * 1000);
const dateTime = (value: number) => new Intl.DateTimeFormat(locale, {
  month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit", hour12: false,
}).format(timestamp(value));
const day = (value: number) => new Intl.DateTimeFormat(locale, {
  month: "long", day: "numeric", weekday: "long",
}).format(timestamp(value));
function relative(value: number, now: number, post = false) {
  if(localStorage.getItem("hb-time")==="date")return dateTime(value);
  const minutes = Math.floor(Math.max(0, now - value) / 60);
  if (minutes < 1) return tr("刚刚");
  if (minutes < 60) return tr("{0} 分钟前", minutes);
  if (post && minutes < 24 * 60) return tr("{0} 小时前", Math.floor(minutes / 60));
  return dateTime(value);
}

function Avatar({ member, size = "normal" }: { member?: Member; size?: "normal" | "small" | "large" }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [member?.avatar]);
  return <span className={`avatar avatar-${size}`}>
    {member?.avatar && !failed
      ? <img src={member.avatar} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} />
      : (member?.name ?? "H").slice(0, 1)}
  </span>;
}

function PlatformPill({ platform }: { platform: Platform }) {
  const Icon = platform === "youtube" ? Play : platform === "bilibili" ? Tv : null;
  return <span className={`platform-pill ${platform}`}>{Icon && <Icon size={13} />}{platforms[platform]}</span>;
}

function Cover({ activity, className = "" }: { activity: Activity; className?: string }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [activity.thumbnail]);
  return <span className={`cover ${className}`}>
    {activity.thumbnail && !failed
      ? <img src={activity.thumbnail} alt="" loading="lazy" referrerPolicy="no-referrer" onError={() => setFailed(true)} />
      : activity.kind === "live" ? <Radio size={25} /> : <Film size={25} />}
  </span>;
}

function Choice({ label, value, options, change }: {
  label: string; value: string; options: Array<[string, string]>; change: (value: string) => void;
}) {
  return <label className="select-control">
    <span className="sr-only">{label}</span>
    <select value={value} onChange={event => change(event.target.value)}>
      {options.map(([key, text]) => <option key={key} value={key}>{text}</option>)}
    </select>
    <ChevronDown size={13} aria-hidden="true" />
  </label>;
}

function Empty({ title, description, action }: { title: string; description: string; action?: React.ReactNode }) {
  return <div className="empty"><div className="empty-icon"><CalendarClock size={22} /></div>
    <strong>{title}</strong><p>{description}</p>{action}
  </div>;
}

type BookmarkControls = {
  saved: ReadonlySet<string>;
  pending: boolean;
  set: (id: string, saved: boolean) => Promise<boolean>;
};

function canBookmark(activity: Activity) {
  return activity.kind !== "live" || isReplay(activity);
}

function BookmarkButton({ activity, bookmarks }: { activity: Activity; bookmarks: BookmarkControls }) {
  const saved = bookmarks.saved.has(activity.id);
  const label = saved ? tr("取消收藏") : tr("收藏");
  return <MotionBookmark key={activity.id} className={`icon-button content-bookmark ${saved ? "selected" : ""}`}
    saved={saved} label={`${label} ${activity.title}`} title={label} pending={bookmarks.pending}
    toggle={() => bookmarks.set(activity.id, !saved)} />;
}

function ActivityRow({ activity, member, now, select, bookmarks }: {
  activity: Activity; member?: Member; now: number; select: () => void; bookmarks: BookmarkControls;
}) {
  const wb = useWorkbench();
  const translation = useTweetTranslation(activity);
  const [preview, setPreview] = useState(false);
  const detail = activity.kind === "post" || activity.kind === "dynamic";
  const received = tr("首次收到 {0}", dateTime(activity.receivedAt));
  const timeTooltip = detail && !activity.dateUnknown
    ? tr("发布于 {0} · {1}", dateTime(activity.publishedAt), received) : received;
  const pendingVideo = isYoutubeVideoPending(activity);
  const typeLabel = activity.liveStatus === "ended" ? (isReplay(activity) ? tr("录播") : activity.platform === "youtube" ? tr("类型待核对") : tr("直播已结束"))
    : activity.liveStatus ? tr("直播状态待确认") : pendingVideo ? tr("类型待核对") : kinds[activity.kind];
  return <article className="activity-item" data-row-key={activity.id}>
    <div className="activity-content"><button className="activity-row" onClick={detail ? () => setPreview(true) : isMedia(activity) ? () => wb.play(activity) : select} aria-label={tr("打开 {0}", activity.title)}>
      {detail ? <Avatar member={member} /> : <Cover activity={activity} className="row-cover" />}
      <span className="row-main">
        <span className="row-meta"><strong>{publisherOf(activity)}</strong>
          <PlatformPill platform={activity.platform} />
          <span>{typeLabel}</span>
          {activity.role === "fan" && <span>{tr("字幕组")}</span>}
        </span>
        <span className={detail ? `row-title post-text ${translation.showTranslation ? "translated" : ""}` : "row-title"}>{detail ? translation.text : activity.title}</span>
        {activity.kind === "dynamic" && activity.thumbnail && <span className="dynamic-image">
          <img key={activity.thumbnail} src={activity.thumbnail} alt={tr("动态配图")} loading="lazy" referrerPolicy="no-referrer"
            onError={e => { e.currentTarget.hidden = true; }}/>
        </span>}
      </span>
      <span className="row-time" title={timeTooltip}>
        {activity.dateUnknown ? tr("发布时间待确认") :
          <time dateTime={timestamp(activity.publishedAt).toISOString()}>{relative(activity.publishedAt, now, detail)}</time>}
        <ArrowUpRight size={15} />
      </span>
    </button>
      {canBookmark(activity) && (!pendingVideo || bookmarks.saved.has(activity.id)) && <BookmarkButton activity={activity} bookmarks={bookmarks} />}
      <MaterialMenu activity={activity} />
    </div>
    <TweetTranslationActions state={translation} />
    {preview && <ActivitySheet item={activity} member={member} name={typeLabel} open={select}
      translation={translation} close={() => setPreview(false)} />}
  </article>;
}

function LiveCard({ activity, member }: { activity: Activity; member?: Member }) {
  const wb = useWorkbench();
  return <article className="video-tile" data-row-key={activity.id}><button className="live-card" onClick={() => wb.play(activity)}>
    <div className="live-image">
      <Cover activity={activity} />
      <span className={`live-label ${activity.liveStatus}`}>
        {activity.liveStatus === "live" ? <span className="dot" /> : <Clock3 size={12} />}
        {activity.liveStatus === "live" ? tr("直播中") : dateTime(activity.publishedAt)}
      </span>
    </div>
    <div className="live-details">
      <div className="live-title">{activity.title}</div>
      <div className="live-by"><Avatar member={member} size="small" /><span className="live-publisher">{publisherOf(activity)}</span><PlatformPill platform={activity.platform} /></div>
    </div>
  </button><MaterialMenu activity={activity} /></article>;
}

function ActivityTimeline({ activities, members, now, select, bookmarks }: {
  activities: Activity[]; members: Map<string, Member>; now: number; select: (activity: Activity) => void; bookmarks: BookmarkControls;
}) {
  const sections = new Map<string, Activity[]>();
  for (const activity of activities) {
    const label = activity.dateUnknown ? tr("发布时间待确认") : day(activity.publishedAt);
    const group = sections.get(label);
    if (group) group.push(activity);
    else sections.set(label, [activity]);
  }
  return Array.from(sections, ([label, items]) => <div className="day-group" key={label}>
    <h3>{label}</h3>
    <div className="activity-list">{items.map(activity => <ActivityRow key={activity.id} activity={activity}
      now={now} member={members.get(activity.memberIds[0])} select={() => select(activity)} bookmarks={bookmarks} />)}</div>
  </div>);
}

function youtubeVideoId(activity: Activity) {
  return /^youtube:([A-Za-z0-9_-]{11})$/.exec(activity.id)?.[1];
}

function VideoThumbnail({ activity }: { activity: Activity }) {
  const [index, setIndex] = useState(0);
  useEffect(() => setIndex(0), [activity.thumbnail, activity.id]);
  const id = youtubeVideoId(activity);
  const short = activity.kind === "short";
  const quality = short ? ["oardefault", "hqdefault"] : ["maxresdefault", "hqdefault"];
  const preferred = id ? quality.map(size => `https://i.ytimg.com/vi/${id}/${size}.jpg`) : [];
  const sources = activity.thumbnail ? [...preferred, activity.thumbnail] : preferred;
  const url = sources[index];
  const tryNext = () => setIndex(current => current === index ? current + 1 : current);
  return <span className="media-image">
    {url ? <img src={url} alt="" loading="lazy" decoding="async" referrerPolicy="no-referrer"
      onError={tryNext} onLoad={event => { if (index < preferred.length && event.currentTarget.naturalWidth < 200) tryNext(); }} />
      : <Film size={24} />}
    {short && <span className="short-play" aria-hidden="true"><Play size={14} fill="currentColor" /></span>}
  </span>;
}

function VideoCard({ activity, member, select, bookmarks }: {
  activity: Activity; member?: Member; select: () => void; bookmarks: BookmarkControls;
}) {
  const short = activity.kind === "short";
  const label = short ? tr("播放 Shorts") : isReplay(activity) ? tr("打开录播") : tr("打开视频");
  return <article className="video-tile" data-row-key={activity.id}><button className="media-card" onClick={select} title={activity.title}
    aria-label={`${label} ${activity.title}`}>
    <VideoThumbnail activity={activity} />
    <span className="media-info">
      {!short && <Avatar member={member} />}
      <span className="media-text">
        <strong className="media-title">{activity.title}</strong>
        <span className="media-meta">
          <span className="media-publisher">{publisherOf(activity)}</span>
          {!short && <PlatformPill platform={activity.platform} />}
        </span>
        {!activity.dateUnknown && <span className="media-date">{dateTime(activity.publishedAt)}</span>}
      </span>
    </span>
  </button><BookmarkButton activity={activity} bookmarks={bookmarks} /><MaterialMenu activity={activity} /></article>;
}

const videoTabs = [["videos", "普通视频", Film], ["shorts", "Shorts", Smartphone]] as const;
const liveTabs = [["live", "直播", Radio], ["replays", "录播", Film]] as const;
const postTabs = [["tweets", "推文", MessageCircle], ["dynamics", "B 站动态", PanelsTopLeft]] as const;
const followTabs = [["information","信息",Bell],["gallery","画册",Images]] as const;
const bookmarkTabs = [
  ["post", "推文", MessageCircle], ["dynamic", "B 站动态", PanelsTopLeft], ["video", "视频", Film], ["replay", "录播", Radio], ["gallery", "画册", Images], ["fan","二创",Clapperboard],
] as const;
type BookmarkTab = typeof bookmarkTabs[number][0];
type BookmarkVideoTab = "video" | "shorts";

function isReplay(activity: Activity) {
  return activity.kind === "live" && activity.liveStatus === "ended" && (activity.platform === "youtube" && activity.youtubeReplayVerified
    || activity.platform === "bilibili" && activity.url.startsWith("https://www.bilibili.com/video/"));
}

function isYoutubeVideoPending(activity: Activity) {
  return activity.platform === "youtube" && activity.kind === "video" && !activity.youtubeVideoVerified;
}

function newestActivity(a: Activity, b: Activity) {
  return Number(a.dateUnknown) - Number(b.dateUnknown) || b.publishedAt - a.publishedAt || b.id.localeCompare(a.id);
}

function VideosSection({ view, activities, members, now, open, bookmarks, heading, rotateShorts = true, context="" }: {
  view: "videos" | "shorts" | "replays"; activities: Activity[]; members: Map<string, Member>; now: number;
  open: (url: string) => void; bookmarks: BookmarkControls; heading?: ReactNode; rotateShorts?: boolean; context?:string;
}) {
  const wb = useWorkbench();
  const replay = view === "replays";
  const layoutKey = replay ? "holo-replay-layout" : "holo-video-layout";
  const [layout, setLayout] = useState<"list" | "grid">(() => {
    const saved = localStorage.getItem(layoutKey);
    return saved === "grid" || saved === "list" ? saved : replay ? "grid" : "list";
  });
  const slot=(rotateShorts?"feed:":"bookmarks:")+view+context;
  const [videoPages, setVideoPages] = usePage(slot+":pages",1);
  const [rotation, setRotation] = usePage(slot+":rotation",0);
  const [error, setError] = useState("");
  const rotating = view === "shorts" && rotateShorts;
  const canRotate = rotating && activities.length > shortBatchSize;
  const period = Math.floor(now / shortRotationSeconds);
  const [run, setRun] = usePage<{ period: number; ids: string[] }|undefined>(slot+":run",undefined);
  const current = run?.period === period ? run : undefined;
  const byId = new Map(rotating ? activities.map(item => [item.id, item]) : []);
  const shorts = !rotating ? activities : current
    ? current.ids.flatMap(id => byId.get(id) ?? [])
    : shortBatch(activities, now, rotation);
  useEffect(() => {
    if (run && run.period !== period) {
      setRun(undefined);
      document.querySelector("main")?.scrollTo({ top: 0 });
    }
  }, [period, run]);
  function appendShorts() {
    const ids = shorts.map(item => item.id);
    const next = shortBatch(activities, now, rotation, ids);
    setRun({ period, ids: ids.concat(next.map(item => item.id)) });
  }
  const videoLimit = videoPages * (layout === "grid" ? 9 : 15);

  function switchLayout(next: "list" | "grid") {
    localStorage.setItem(layoutKey, next);
    setLayout(next);
  }

  async function playShort(index: number) {
    setError("");
    let start = -1;
    const clips = [];
    for (const [position, activity] of shorts.entries()) {
      const id = youtubeVideoId(activity);
      if (!id) continue;
      if (position === index) start = clips.length;
      clips.push({ id, title: activity.title, publisher: activity.publisher, activity });
    }
    try {
      if (start < 0) throw new Error(tr("无法读取这条 Shorts 的视频编号"));
      await invoke("play_shorts", { clips, start });
      if(shorts[index])remember(shorts[index],1);
    } catch (error) {
      setError(errorText(error));
    }
  }

  if (view === "shorts") return <section className="media-section" aria-label="Shorts">
    <div className="section-heading">
      {heading ?? <h2><Smartphone size={19} /> Shorts</h2>}
      {canRotate && <div className="short-batch"><span>{tr("每 30 分钟轮换")}</span>
        <button className="secondary" onClick={() => { setRun(undefined); setRotation(value => value + 1); }}><RefreshCw size={14} /> {tr("换一批")}</button></div>}
    </div>
    {error && <p className="notice error" role="alert">{error}</p>}
    {shorts.length === 0 ? <p className="media-empty">{rotateShorts ? tr("暂无匹配的 Shorts") : tr("还没有收藏的 Shorts")}</p>
      : <div className="short-grid">{shorts.map((activity, index) => <VideoCard key={index + ":" + activity.id}
        activity={activity} select={() => void playShort(index)} bookmarks={bookmarks} />)}</div>}
    {shorts.length > 0 && <BackToTop />}
    {rotating && activities.length > 1 && <BatchTail count={Math.min(shortBatchSize, activities.length)}
      label={tr("条 Shorts")} wraps={shorts.length + shortBatchSize > activities.length} append={appendShorts} />}
  </section>;

  const title = replay ? tr("录播") : tr("视频投稿");
  return <section className="media-section" aria-label={title}>
      <div className="section-heading">
        {heading ?? <h2><Film size={19} /> {title}</h2>}
        <FilterTabs<"list" | "grid"> id="media-layout" className="media-layout" label={tr("{0}排列", title)}
          value={layout} change={switchLayout} items={[
            ["list", <><List size={15} /> {tr("列表")}</>], ["grid", <><LayoutGrid size={14} /> {tr("大封面")}</>],
          ]} />
      </div>
      {error && <p className="notice error" role="alert">{error}</p>}
      {activities.length === 0 ? <p className="media-empty">{heading ? tr("还没有收藏的{0}",title) : tr("暂无匹配的{0}",title)}</p> : layout === "list"
        ? <ActivityTimeline activities={activities.slice(0, videoLimit)} members={members} now={now} select={item => open(item.url)} bookmarks={bookmarks} />
        : <div className="video-grid">{activities.slice(0, videoLimit).map(activity => <VideoCard key={activity.id}
          activity={activity} member={members.get(activity.memberIds[0])} select={() => wb.play(activity)} bookmarks={bookmarks} />)}</div>}
      {videoLimit < activities.length && <button className="secondary load-more" onClick={() => setVideoPages(value => value + 1)}>{tr("更多{0}",title)}</button>}
  </section>;
}

function BookmarksView({ data, open, bookmarks }: {
  data: Snapshot; open: (url: string) => void; bookmarks: BookmarkControls;
}) {
  const [tab, setTab] = usePage<BookmarkTab>("bookmarkTab","post");
  const [videoTab, setVideoTab] = usePage<BookmarkVideoTab>("bookmarkMedia","video");
  const videoTabButtons = useRef<HTMLDivElement>(null);
  const category = tab === "video" ? videoTab : tab;
  function changeVideoTab(next: BookmarkVideoTab) {
    if (next === videoTab) return;
    setVideoTab(next);
    requestAnimationFrame(() => videoTabButtons.current?.querySelector<HTMLButtonElement>("[aria-pressed='true']")?.focus());
  }
  return <>
    <ViewTabs value={tab} tabs={bookmarkTabs} label={tr("收藏分类")} prefix="bookmark" change={setTab} />
    <div id="bookmark-panel" role="tabpanel" aria-labelledby={`bookmark-tab-${tab}`}>
      {category==="fan" ? <FanPage saved data={data} open={open} bookmarks={bookmarks}/> : category === "gallery" ? <Gallery data={data} saved /> : <BookmarkSection key={category} data={data} category={category} open={open} bookmarks={bookmarks}
        heading={tab === "video" ? <FilterTabs<BookmarkVideoTab> id="bookmark-format" ref={videoTabButtons}
          className="media-layout" label={tr("收藏视频类型")} value={videoTab} change={changeVideoTab} items={[
            ["video", <><Film size={16} /> {tr("视频投稿")}</>], ["shorts", <><Smartphone size={16} /> Shorts</>],
          ]} /> : undefined} />}
    </div>
  </>;
}

function BookmarkSection({ data, category, open, bookmarks, heading }: {
  data: Snapshot; category: Exclude<BookmarkTab,"gallery"|"fan"> | "shorts"; open: (url: string) => void; bookmarks: BookmarkControls; heading?: ReactNode;
}) {
  const [limit, setLimit] = usePage("saved-limit:"+category,15);
  const [words,type]=usePage("saved-search:"+category,"");
  const [who,select]=usePage("saved-owner:"+category,"");
  const [from,since]=usePage("saved-since:"+category,"");
  const [retained, setRetained] = useState<Activity[]>([]);
  const members = useMemo(() => new Map(data.members.map(member => [member.id, member])), [data.members]);
  const items = [...data.bookmarks, ...retained.filter(activity => !bookmarks.saved.has(activity.id))].filter(activity => {
    if (who && !activity.memberIds.includes(who))return false;
    if(from&&activity.publishedAt<new Date(from+"T00:00:00").valueOf()/1000)return false;
    if(words.trim()&&![activity.title,activity.summary,activity.publisher,activity.url,...activity.memberIds.map(id=>members.has(id)?memberSearch(members.get(id)!):"")].join(" ").toLowerCase().includes(words.toLowerCase().trim()))return false;
    if (category === "replay") return isReplay(activity);
    if (category === "video") return activity.kind === "video" && !isYoutubeVideoPending(activity);
    return activity.kind === (category === "shorts" ? "short" : category);
  }).sort(newestActivity);
  const controls: BookmarkControls = {
    ...bookmarks,
    async set(id, saved) {
      if (!saved) {
        const activity = items.find(item => item.id === id);
        if (activity) setRetained(current => [...current.filter(item => item.id !== id), activity]);
      }
      const success = await bookmarks.set(id, saved);
      if (saved ? success : !success) {
        setRetained(current => current.filter(item => item.id !== id));
      }
      return success;
    },
  };
  const media = category === "video" ? "videos" : category === "shorts" ? "shorts" : category === "replay" ? "replays" : null;
  return <>
    <div className="workbench-top">
      <label className="search-field"><Search size={14}/><input type="search" placeholder={tr("搜索本类收藏")} value={words} onChange={e=>type(e.target.value)}/></label>
      <select className="hb-select" aria-label={tr("按成员查收藏")} value={who} onChange={e=>select(e.target.value)}><option value="">{tr("全部成员")}</option>{data.members.filter(m=>data.bookmarks.some(a=>a.memberIds.includes(m.id))).map(m=><option key={m.id} value={m.id}>{m.name}</option>)}</select>
      <label className="workbench-control">{tr("发布于")} <input className="hb-select" type="date" value={from} onChange={e=>since(e.target.value)}/> {tr("之后")}</label>
      {(who||words||from)&&<button className="subtle" onClick={()=>{type("");select("");since("")}}>{tr("清除筛选")}</button>}
    </div>
    {category === "video" && data.bookmarks.some(isYoutubeVideoPending) && <p className="notice muted" role="status">{tr("部分 YouTube 收藏正在核对类型。")}</p>}
    {media && (items.length > 0 || heading) ? <VideosSection view={media} heading={heading} rotateShorts={false}
      activities={items} members={members} now={data.now} open={open} bookmarks={controls} />
      : items.length === 0 ? <Empty title={who||words||from?tr("没有符合条件的收藏"):tr("还没有收藏")} description={who||words||from?tr("试试清除筛选。"):tr("点击内容旁的书签图标即可收藏。")} /> : <>
        <ActivityTimeline activities={items.slice(0, limit)} members={members} now={data.now} select={item => open(item.url)} bookmarks={controls} />
        {items.length > limit && <button className="load-more secondary" onClick={() => setLimit(limit + 15)}>{tr("加载更多")}</button>}
      </>}
  </>;
}

function FavoritePage({data,browse}:{data:Snapshot;browse:()=>void}){
  const [tab,choose]=usePage<typeof followTabs[number][0]>("favTab","information");
  const {destination}=useWorkbench();
  useEffect(()=>{ if(destination?.view==="favorites")choose(destination.artMember?"gallery":"information"); },[destination]);
  return <>
    <ViewTabs value={tab} tabs={followTabs} label={tr("我推分类")} prefix="follow" change={choose}/>
    <div id="follow-panel" role="tabpanel" aria-labelledby={`follow-tab-${tab}`}>
      {tab==="gallery"?<Gallery data={data} initialMember={destination?.artMember} browse={browse}/>:<FollowView snapshot={data} browseMembers={browse}/>}
    </div>
  </>;
}

function Sidebar({ data, view, setView }: { data: Snapshot; view: View; setView: (view: View, animate?: boolean) => void }) {
  const wb = useWorkbench();
  const unread = followedInbox(wb.data.inbox, data).filter(event => !event.read).length;
  const enabled = data.sources.filter(source => source.enabled);
  const errors = enabled.filter(source => source.error).length;
  const status = data.syncing ? tr("正在同步") : errors ? tr("{0} 个来源待恢复", errors) : tr("{0} 个来源已启用", enabled.length);
  const phone=useHandset();
  if(phone)return <HandNav view={view} views={views} setView={setView} status={status} warning={!!errors} unread={unread}/>;
  return <aside className="sidebar">
    <div className="logo"><img src={appIcon} alt="" /><Wordmark /></div>
    <nav aria-label={tr("应用导航")}>
      {(["all", "projects", "live", "tweets", "videos", "fan", "bookmarks", "materials", "favorites", "calendar", "members", "settings"] as View[]).map(key => {
        const { icon: Icon } = views[key];
        const title = tr(views[key].title);
        const active = view === key || key === "videos" && view === "shorts" || key === "live" && view === "replays"
          || key === "tweets" && view === "dynamics";
        return <button key={key} className={`nav-button ${active ? "active" : ""}`} onClick={() => setView(key, !active)}
          aria-label={title} title={title} aria-current={active ? "page" : undefined}>
          {active && <i aria-hidden="true" className="nav-ink" />}
          <Icon size={19} strokeWidth={1.8} /><span>{title}</span>
          {key === "favorites" && unread > 0 && <span className="nav-count">{unread}</span>}
        </button>;
      })}
      <button className="black-box-trigger" aria-label={tr("小黑盒")} aria-current={view==="blackBox"?"page":undefined}
        onClick={()=>setView("blackBox", view !== "blackBox")} />
    </nav>
    <button className="side-status" title={tr("{0} · 查看订阅状态", status)} aria-label={tr("{0} · 查看订阅状态", status)}
      onClick={() => {
        setView("settings");
        requestAnimationFrame(() => document.getElementById("subscription-status")?.scrollIntoView({ block: "start" }));
      }}>
      <span className={`dot ${errors ? "warn" : "good"}`} />
      <span>{status}</span>
    </button>
  </aside>;
}

function FeedView({ data, view, changeView, save, open, bookmarks, liveControls, projectSummary, scope }: {
  scope: (value:Filters)=>void;
  liveControls: LiveControls;
  data: Snapshot; view: FeedPage; changeView: (view: View) => void;
  save: (settings: Settings) => Promise<boolean>; open: (url: string) => void; bookmarks: BookmarkControls; projectSummary?: ReactNode;
}) {
  const wb = useWorkbench();
  const [filters, setFilters] = usePage<Filters>("filter:"+view,()=>normalizeFilters(view,defaultFilters));
  useEffect(() => { scope(filters); }, [filters,scope]);
  const { page, allowedPlatforms, allowedKinds, allowedRoles } = filterOptions(view, filters.platform);
  const [presetName, setPresetName] = useState("");
  const [adding, setAdding] = useState(false);
  const [limit, setLimit] = usePage("limit:"+view,15);
  const [query, setQuery] = usePage("query:"+view,"");
  const memberMap = useMemo(() => new Map(data.members.map(member => [member.id, member])), [data.members]);
  const favoriteOnly = view === "favorites" || filters.favoritesOnly;
  const oldFilters = useRef({filters,query});
  useEffect(()=>{if(oldFilters.current.filters!==filters || oldFilters.current.query!==query)setLimit(15);oldFilters.current={filters,query}},[filters,query]);

  const items = view === "shorts"
    ? Array.from(new Map([...data.shortCatalog, ...data.activities.filter(item => item.kind === "short")].map(item => [item.id, item])).values())
    : data.activities;
  const keyword=query.trim().toLowerCase();
  const memberIds=new Set(keyword?data.members.filter(m=>memberSearch(m).includes(keyword)).map(m=>m.id):[]);
  const matching = items.filter(activity =>
    (!page || page.includes(activity.kind)) &&
    (view !== "live" || activity.liveStatus !== "ended") &&
    (view !== "replays" || isReplay(activity)) &&
    (!favoriteOnly || activity.memberIds.some(id => data.settings.favorites.includes(id))) &&
    (filters.platform === "all" || activity.platform === filters.platform) &&
    (filters.kind === "all" || activity.kind === filters.kind) &&
    (filters.member === "all" || activity.memberIds.includes(filters.member)) &&
    (filters.role === "all" || activity.role === filters.role) &&
    (!keyword || activity.memberIds.some(id=>memberIds.has(id)) || `${activity.publisher} ${activity.title} ${activity.summary}`.toLowerCase().includes(query.trim().toLowerCase())));
  const pendingVideos = view === "videos" ? matching.filter(isYoutubeVideoPending).length : 0;
  const visible = filters.kind === "video" ? matching.filter(activity => !isYoutubeVideoPending(activity)) : matching;
  function isFreshLive(activity: Activity) {
    const validity = activity.platform === "bilibili" ? 660
      : activity.liveStatus === "upcoming" && activity.publishedAt > data.now ? 1200 : 270;
    return activity.statusAt !== null && data.now - activity.statusAt <= validity;
  }
  const live = visible.filter(activity => activity.liveStatus === "live" && isFreshLive(activity))
    .sort((a, b) => b.publishedAt - a.publishedAt);
  const upcoming = visible.filter(activity => activity.liveStatus === "upcoming" && isFreshLive(activity))
    .sort((a, b) => a.publishedAt - b.publishedAt);
  const timeline = visible.filter(activity => !["live", "upcoming"].includes(activity.liveStatus ?? "") || !isFreshLive(activity))
    .sort(newestActivity);
  const showLive = view !== "replays" && (!page || page.includes("live")) && (filters.kind === "all" || filters.kind === "live");
  const setFilter = <K extends keyof Filters>(key: K, value: Filters[K]) =>
    setFilters(current => normalizeFilters(view, { ...current, [key]: value }));
  const presets = data.settings.presets.filter(preset =>
    (!page || preset.kind === "all" || page.some(kind => kind === preset.kind)) &&
    (preset.platform === "all" || allowedPlatforms.some(([platform]) => platform === preset.platform)) &&
    filterOptions(view, preset.platform).allowedRoles.some(role => preset.role === "all" || preset.role === role));
  const phone=useHandset();
  const base=normalizeFilters(view,defaultFilters);
  const extra=[filters.member!=="all",filters.role!=="all",filters.platform!==base.platform,filters.kind!==base.kind].filter(Boolean).length;
  const searchBox=(
      <label className="search-field"><Search size={16} /><input aria-label={tr("搜索活动")} placeholder={view === "tweets" ? tr("搜索推文") : view === "dynamics" ? tr("搜索 B 站动态") : view === "videos" ? tr("搜索视频") : view === "shorts" ? tr("搜索 Shorts") : tr("搜索活动")} value={query} onChange={e => setQuery(e.target.value)} /></label>
  );
  const platformBar=<>{allowedPlatforms.length > 1 ? <FilterTabs<string> id="feed-platform" label={tr("平台筛选")}
        value={filters.platform} change={key => setFilter("platform", key)}
        items={[["all", "全部平台"], ...allowedPlatforms]} /> : <PlatformPill platform={allowedPlatforms[0][0]} />}</>;
  const advanced=<>
    <div className="filterbar secondary-filters">
      <SlidersHorizontal size={15} className="muted" />
      {view !== "videos" && allowedKinds.length > 1 && <Choice label={tr("活动类型")} value={filters.kind}
        options={[["all",tr("全部活动")], ...allowedKinds.map((kind): [string, string] => [kind, kinds[kind]])]}
        change={v => setFilter("kind", v)} />}
      <Choice label={tr("成员")} value={filters.member} options={[["all",tr("全部成员")], ...data.members.map(member => [member.id, member.name] as [string, string])]} change={v => setFilter("member", v)} />
      {allowedRoles.length > 1 && <Choice label={tr("发布来源")} value={filters.role}
        options={[["all",tr("全部来源")], ...allowedRoles.map((role): [string, string] => [role, roleNames[role]])]}
        change={v => setFilter("role", v)} />}
      {view !== "favorites" && <button className={`subtle ${favoriteOnly ? "accent" : ""}`}
        title={tr("本人发布或参与的活动，通知仅跟随发布者")} aria-pressed={favoriteOnly} onClick={() => setFilter("favoritesOnly", !filters.favoritesOnly)}><Heart size={15} /> {favoriteOnly?tr("我推 · 含参与"):tr("我推")}</button>}
      <button className="subtle save-preset" onClick={() => setAdding(!adding)}><Bookmark size={15} /> {tr("保存筛选")}</button>
    </div>
    {presets.length > 0 && <div className="presets">
      {presets.map(preset => <span className="preset" key={preset.id}>
        <button onClick={() => setFilters(normalizeFilters(view, preset))}>{preset.name}</button>
        <button aria-label={tr("删除预设 {0}", preset.name)} onClick={() => void save({ ...data.settings, presets: data.settings.presets.filter(item => item.id !== preset.id) })}><Close size={13} /></button>
      </span>)}
    </div>}
    {adding && <form className="inline-form" onSubmit={async event => {
      event.preventDefault();
      if (presetName.trim() && await save({ ...data.settings, presets: [...data.settings.presets,
        { ...filters, favoritesOnly: favoriteOnly, id: crypto.randomUUID(), name: presetName.trim() }] })) {
        setAdding(false); setPresetName("");
      }
    }}><input aria-label={tr("筛选预设名称")} placeholder={tr("例如 我推 · 仅直播")} maxLength={40} value={presetName} onChange={e => setPresetName(e.target.value)} required autoFocus />
      <button className="primary" type="submit">{tr("保存")}</button>
    </form>}
  </>;
  const clearFilters=<>
    {(query.trim()||favoriteOnly||filters.member!=="all"||filters.role!=="all"||filters.platform!==normalizeFilters(view,defaultFilters).platform||filters.kind!==normalizeFilters(view,defaultFilters).kind)&&<div className="workbench-top">
      <button className="subtle" onClick={()=>{setQuery("");setFilters(normalizeFilters(view,defaultFilters))}}>{tr("清除本页筛选")}</button>
      {favoriteOnly&&!data.settings.favorites.length&&<button className="secondary" onClick={()=>changeView("members")}>{tr("选择我推")}</button>}
      {!!query.trim()&&<button className="secondary" onClick={()=>window.dispatchEvent(new CustomEvent("history-query",{detail:query}))}><Search size={14}/>{tr("在本机历史中查找")}</button>}
    </div>}
  </>;
  return <>
    {phone ? <HandFilters search={searchBox} favorites={favoriteOnly} count={visible.length}
      filters={extra} toggleFavorites={()=>setFilter("favoritesOnly",!filters.favoritesOnly)}
      reset={()=>{setQuery("");setFilters(base);setAdding(false)}}>
      <div className="filterbar">{platformBar}</div>
      {advanced}{clearFilters}
    </HandFilters> : <>
      <div className="filterbar">{platformBar}{searchBox}</div>
      {advanced}{clearFilters}
    </>}
    {pendingVideos > 0 && <p className="notice muted" role="status">{tr("有")} {pendingVideos} {tr("条 YouTube 投稿正在核对类型。")}</p>}
    {view === "videos" || view === "shorts" || view === "replays" ? <VideosSection view={view} key={JSON.stringify([filters, query])} context={JSON.stringify([filters,query])}
      activities={timeline} members={memberMap} now={data.now} open={open} bookmarks={bookmarks} />
      : view === "favorites" && data.settings.favorites.length === 0 ? <Empty title={tr("选一位你推的成员")}
      description={tr("收藏后，在这里集中查看他们的直播、投稿和推文。")}
      action={<button className="primary" onClick={() => changeView("members")}>{tr("浏览成员")} <ArrowRight size={15} /></button>} /> : <>
      {showLive && <section className="live-section">
        <div className="section-heading"><h2><Radio size={19} /> {tr("正在直播")} <span className="count">{live.length}</span></h2>
          {view !== "live" && <button className="subtle" onClick={() => changeView("live")}>{tr("查看直播")} <ArrowRight size={15} /></button>}
        </div>
        {live.length ? <div className="live-grid">{(view === "live" ? live : live.slice(0,3)).map(activity =>
          <LiveCard key={activity.id} activity={activity} member={memberMap.get(activity.memberIds[0])} />)}</div>
          : <div className="no-live"><Radio size={17} /> {data.syncing ? tr("正在检查直播状态…") : tr("当前筛选下暂无正在直播")}</div>}
        {upcoming.length > 0 && <>
          <div className="section-heading upcoming"><h2><CalendarClock size={18} /> {tr("即将开播")} <span className="count">{upcoming.length}</span></h2></div>
          <div className="schedule-list">{(view === "live" ? upcoming : upcoming.slice(0,3)).map(activity =>
            <div className="schedule-entry" data-row-key={activity.id} key={activity.id}><button className="schedule-row" onClick={() => wb.play(activity)}>
              <span className="schedule-time"><Clock3 aria-hidden size={13}/>{dateTime(activity.publishedAt)}</span>
              <Avatar member={memberMap.get(activity.memberIds[0])} size="small" />
              <span className="schedule-by" title={publisherOf(activity)}>{publisherOf(activity)}</span>
              <span className="schedule-title">{activity.title}</span>
              <PlatformPill platform={activity.platform} /><ArrowUpRight size={15} />
            </button><LiveFollowButton live={activity} controls={liveControls} /><MaterialMenu activity={activity} /></div>)}</div>
        </>}
      </section>}
      {projectSummary}
      {(view !== "live" || timeline.length > 0) && <section className="feed-section">
        <div className="section-heading"><h2><Clock3 size={18} /> {feedSectionNames[view]}</h2></div>
        {timeline.length === 0 ? <Empty title={data.syncing ? tr("正在读取来源") : tr("没有匹配的活动")}
          description={data.syncing ? tr("收到的活动会自动显示在这里。") : tr("可调整筛选，或在设置中查看订阅状态。")} /> :
          <ActivityTimeline activities={timeline.slice(0, limit)} members={memberMap} now={data.now} select={item => open(item.url)} bookmarks={bookmarks} />}
        {limit < timeline.length && <button className="load-more secondary" onClick={() => setLimit(limit + 15)}>{tr("加载更多")}</button>}
      </section>}
    </>}
  </>;
}

function MemberDetail({data,member,bookmarks,liveControls,open,save,run,close,preferences,relatedProjects,showProject}:{
  relatedProjects:{id:string;title:string}[];showProject:(id:string)=>void;
  data:Snapshot; member:Member; bookmarks:BookmarkControls;liveControls:LiveControls;open:(url:string)=>void;
  save:(settings:Settings)=>Promise<boolean>;run:SettingsAction;close:()=>void; preferences:(group:Group)=>void;
}){
  const ref=useRef<HTMLDialogElement>(null);
  const [tab,setTab]=useState<"posted"|"guest">("posted");
  const [saving,setSaving]=useState(false);
  const [note,tell]=useState("");
  const wb=useWorkbench();
  const [permission,access]=useState(0);
  useEffect(()=>{const el=ref.current;el?.showModal();void invoke<number>("notification_access",{request:false}).then(access).catch(()=>access(-1));return ()=>el?.close()},[]);
  const favorites=data.settings.favorites;
  const followed=favorites.includes(member.id);
  const accounts=data.sources.filter(s=>s.memberId===member.id&&s.role!=="fan");
  const dates=(anniversaries as Record<string,{birthday?:string;debutDate?:string}>)[member.id];
  const events=data.activities.filter(a=>a.memberIds.includes(member.id));
  const next=events.filter(a=>a.liveStatus==="upcoming" && a.publishedAt>data.now).sort((a,b)=>a.publishedAt-b.publishedAt)[0];
  const related=events.filter(a=>a.id!==next?.id&&(tab==="posted"?a.memberIds[0]===member.id&&a.role!=="fan":a.memberIds[0]!==member.id||a.role==="fan")).sort(newestActivity);
  const preview=reminderSummary(data,wb.data.rules,member.id,"live",permission);
  async function toggle(){
    setSaving(true);
    try{
      const ok=await save({...data.settings,favorites:followed?favorites.filter(id=>id!==member.id):[...favorites,member.id]});
      tell(!ok?tr("没有保存成功，请检查连接。"):followed?tr("已移出我推。订阅来源、素材和作品收藏保留。"):tr("已加入我推，从现在起收取新消息。原先暂停的来源仍然暂停。"));
    }finally{setSaving(false)}
  }
  return <dialog ref={ref} className="detail-pop" aria-label={tr("{0} 的成员主页", member.name)} onCancel={close}
    onClick={e=>{if(e.currentTarget===e.target)close()}}>
    <div>
      <div className="section-heading"><span className="muted">{tr(member.group)}　{tr("/　成员主页")}</span><button className="icon-button" onClick={close} aria-label={tr("关闭成员主页")}><Close size={19}/></button></div>
      <div className="member-hero">
        <Avatar member={member} size="large"/><div><h2>{member.name}</h2><small>{[member.roman, dates?.birthday && tr("生日 ")+dates.birthday,dates?.debutDate && tr("出道 ")+dates.debutDate].filter(Boolean).join(" · ")}</small></div>
        <button className={followed?"secondary accent":"primary"} aria-pressed={followed} disabled={saving} onClick={toggle}><Heart fill={followed?"currentColor":"none"} size={16}/>{followed?tr("已加入我推"):tr("加入我推")}</button>
      </div>
      <div className="workbench-actions">
        {member.profile&&<button className="subtle" onClick={()=>open(member.profile)}>{tr("原站主页 ↗")}</button>}
        {member.x&&<button className="subtle" onClick={()=>open("https://x.com/"+member.x)}>X ↗</button>}
        {member.youtube&&<button className="subtle" onClick={()=>open("https://www.youtube.com/channel/"+member.youtube)}>YouTube ↗</button>}
        {member.bilibili&&<button className="subtle" onClick={()=>open("https://space.bilibili.com/"+member.bilibili)}>{tr("B 站 ↗")}</button>}
      </div>
      {followed&&member.group!=="官方"&&<button className="secondary member-art" onClick={()=>{close();wb.go({view:"favorites",artMember:member.id})}}><Images size={14}/>{tr("查看成员画册")}</button>}
      {note && <p className="accent" role="status">{note}</p>}
      <div className="option-row"><span>{tr("本人开播 ·")} {preview.inbox}<small>{tr("系统横幅 ·")} {preview.popup}　{tr("联动仅参与时不会额外提醒")}</small></span>
        <button className="secondary" onClick={()=>preferences("notifications")}><Bell size={15}/>{tr("提醒设置")}</button></div>
      {next && <div className="next-show"><span><small>{tr("下一场 ·")} {dateTime(next.publishedAt)} · {publisherOf(next)}</small>
        <button onClick={()=>wb.play(next)}>{next.title}</button></span><LiveFollowButton controls={liveControls} live={next}/></div>}
      <div className="section-heading"><h3>{tr("订阅来源")}</h3><button className="subtle" onClick={()=>preferences("sources")}>{tr("管理来源")} <ArrowRight size={14}/></button></div>
      {!accounts.length&&<p className="muted">{tr("暂未单独订阅。加入我推会建立已有账号的订阅。")}</p>}
      {accounts.map(s=><SourceRow key={s.id} source={s} data={data} toggle={source=>void run(()=>invoke("set_source_enabled",{id:source.id,enabled:!source.enabled}),tell)}/>)}
      {member.bilibili&&!accounts.some(s=>s.kind==="biliLive")&&<small>{tr("未订阅 B 站直播间，无法从该平台检查开播。")}</small>}
      {relatedProjects.length>0&&<details className="member-projects"><summary>{tr("相关企划 ·")} {relatedProjects.length}</summary>
        {relatedProjects.map(p=><button className="result-row" key={p.id} onClick={()=>{close();showProject(p.id)}}><span>{p.title}</span><ArrowRight size={15}/></button>)}</details>}
      <FilterTabs<"posted" | "guest"> id="member-posts" label={tr("成员活动")} value={tab}
        change={setTab} items={[["posted","最近发布"],["guest","参与及相关"]]} />
      {!related.length?<p className="muted">{tr("最近列表中还没有这类活动。")}</p>:related.slice(0,8).map(a=><ActivityRow key={a.id} activity={a} member={data.members.find(m=>m.id===a.memberIds[0])} now={data.now} select={()=>open(a.url)} bookmarks={bookmarks}/>)}
    </div>
  </dialog>
}

function MembersView({ data, save, open, detail, preferences }: { detail:(id:string)=>void; preferences:(g:Group)=>void; data: Snapshot; save: (settings: Settings) => Promise<boolean>; open: (url: string) => void }) {
  const phone = useHandset();
  const [group, setGroup] = usePage("memberGroup","all");
  const [query, setQuery] = usePage("memberQuery","");
  const [feedback,tell] = useState<{message:string; top:boolean} | null>(null);
  useEffect(() => {
    if (!feedback) return;
    const timer = window.setTimeout(() => tell(null), 5000);
    return () => clearTimeout(timer);
  }, [feedback]);
  const [reset, confirmReset] = useState(false);
  const [savingFavorites, setSavingFavorites] = useState(false);
  const { favorites } = data.settings;
  const groups = Array.from(new Set(data.members.map(member => member.group)));
  const visible = data.members.filter(member => (group === "all" || member.group === group)
    && `${member.name} ${member.japanese} ${member.roman} @${member.x ?? ""} ${member.aliases?.join(" ") ?? ""}`.toLowerCase().includes(query.trim().toLowerCase()));
  async function saveFavorites(next: Settings["favorites"], top = false) {
    tell(null);
    setSavingFavorites(true);
    try {
      const ok = await save({ ...data.settings, favorites: next });
      if (ok) {
        const added = next.length > favorites.length;
        const message = phone
          ? (added ? tr("已加入我推") : tr("已移出我推"))
          : (added ? tr("已加入我推 · 点击成员头像查看订阅来源") : tr("已移出我推 · 来源订阅、作品收藏和素材保留"));
        tell({top, message});
      }
      return ok;
    } finally {
      setSavingFavorites(false);
    }
  }
  return <>
    <div className="filterbar">
      <FilterTabs<string> id="member-group" label={tr("成员分组")} value={group} change={setGroup}
        items={[["all", "全部"], ...groups.map(key => [key, key] as const)]} />
      <div className="member-actions">
        <label className="search-field"><Search size={16} /><input aria-label={tr("搜索成员")} placeholder={tr("搜索成员")} value={query} onChange={e => setQuery(e.target.value)} /></label>
        <button className="secondary" aria-label={tr("清空全部我推…")} disabled={savingFavorites || favorites.length === 0} onClick={() => confirmReset(true)}>
          <RotateCcw size={15} /> {phone ? tr("重置…") : tr("清空全部我推…")}
        </button>
      </div>
    </div>
    {feedback && <div className={`notice member-feedback ${feedback.top ? "near-top" : ""}`} role="status">
      <span>{feedback.message}</span>
      <button className="subtle" aria-label={tr("提醒设置")} title={tr("提醒设置")} onClick={()=>preferences("notifications")}>
        {phone ? <Bell size={18}/> : tr("提醒设置")}
      </button>
      <button className="icon-button" onClick={()=>tell(null)} aria-label={tr("关闭提示")}><Close size={phone ? 18 : 14}/></button>
    </div>}
    {reset && <ConfirmDelete close={() => confirmReset(false)} request={{
      title: tr("清空全部 {0} 位我推？", favorites.length), action:tr("清空全部我推"),
      description:tr("将停止所有成员的新消息，并隐藏原有提醒。重新加入会从新的关注时间开始。已订阅来源、作品收藏和素材不变。"),
      run: async () => { await saveFavorites([]); },
    }} />}
    <div className="member-grid">
      {visible.map(member => {
        const favorite = favorites.includes(member.id);
        return <article key={member.id} className="member-card">
          <button onClick={()=>detail(member.id)} aria-label={tr("{0} 的成员主页", member.name)}><Avatar member={member} size="large" /></button>
          <div className="member-info">
            <button onClick={()=>detail(member.id)}>{member.name}</button>
            {member.group === "官方" ? <div className="official-links">
              {member.x && <button title={tr("在 X 打开 @{0}", member.x)} onClick={() => open(`https://x.com/${member.x}`)}>@{member.x}</button>}
              {member.youtube && <button onClick={() => open(`https://www.youtube.com/channel/${member.youtube}`)}>YouTube</button>}
              {member.bilibili && <button onClick={() => open(`https://space.bilibili.com/${member.bilibili}`)}>{tr("B 站")}</button>}
            </div> : <span>{(locale==="en" && member.japanese || member.roman) || (member.youtube ? "YouTube" : tr("B 站"))}</span>}
          </div>
          <MemberHeart name={member.name} favorite={favorite} saving={savingFavorites}
            toggle={top => saveFavorites(favorite ? favorites.filter(id => id !== member.id) : [...favorites, member.id], top)} />
        </article>;
      })}
    </div>
    {visible.length === 0 && <Empty title={tr("没有找到成员")} description={tr("试试日文名或英文名。")} />}
  </>;
}

function sourceSummary(source: Source) {
  const message=source.error;
  if(!message || !source.enabled)return;
  if(message.startsWith("已补收部分原帖，"))return tr("原帖已部分补收，完整时间线仍在重试");
  if(message.includes("HTTP 429"))return tr("来源限制了请求频率，稍后自动重试");
  if(source.kind==="x" && /账号搜索未返回公开推文|搜索结果中没有可核对的本人推文/.test(message))
    return source.lastSuccess ? tr("暂时无法核对账号新帖，已保留缓存") : tr("暂时无法核对账号新帖");
  if(/HTTP 50[234]/.test(message))return tr("服务暂不可用，将自动重试");
  return undefined;
}

function SourceRow({ source, data, toggle }: { source: Source; data: Snapshot; toggle: (source: Source) => void }) {
  const summary = sourceSummary(source);
  const detail = source.kind === "biliCollection" ? source.publisher : source.role === "official" ? undefined : roleNames[source.role];
  return <div className="source-row">
    <span className={`dot ${!source.enabled ? "" : source.error ? "warn" : source.lastSuccess ? "good" : "pending"}`} />
    <div className="source-name"><strong>{source.label}</strong><span>{sourceLabels[source.kind]}{detail && ` · ${detail}`}</span></div>
    <div className={source.error ? "source-error" : "muted"}>
      {!source.enabled ? tr("已暂停") : [summary ?? errorText(source.error), source.lastSuccess ? tr("上次成功 {0}", relative(source.lastSuccess, data.now)) : tr("尚未同步"),
        source.error && source.nextPoll > data.now ? tr("{0} 重试", dateTime(source.nextPoll)) : null].filter(Boolean).join(" · ")}
      {summary && <details className="source-diagnostic">
        <summary>{tr("查看同步详情")}</summary>{errorText(source.error)}
      </details>}
    </div>
    <button className={`toggle ${source.enabled ? "on" : ""}`} role="switch" aria-checked={source.enabled}
      aria-label={`${source.label} ${sourceLabels[source.kind]}`} onClick={() => toggle(source)}><span /></button>
  </div>;
}

type SettingsAction = (work: () => Promise<unknown>, displayError?: (error: string) => void) => Promise<boolean>;

function BiliSubscriptionForm({ data, run, creator }: { data: Snapshot; run: SettingsAction; creator: boolean }) {
  const [uid, setUid] = useState("");
  const [label, setLabel] = useState("");
  const [room, setRoom] = useState("");
  const [member, setMember] = useState("none");
  const [dynamic, setDynamic] = useState(creator);
  const [saved, setSaved] = useState(false);
  const [notice, setNotice] = useState("");
  const [pending, setPending] = useState(false);
  return <section className="panel">
    <h2>{creator ? tr("添加 B 站主播") : tr("添加 B 站字幕组")}</h2>
    <form className="form-grid" onSubmit={async event => {
      event.preventDefault();
      setSaved(false);
      setNotice("");
      setPending(true);
      const added = await run(() => invoke("add_bili_account", {
        account: { uid, label, room, memberId: member === "none" ? null : member, dynamic, creator },
      }), setNotice);
      setPending(false);
      if (added) {
        setUid(""); setLabel(""); setRoom(""); setMember("none"); setDynamic(creator);
        setSaved(true);
      }
    }}>
      <label>{tr("空间链接或 UID")}<input value={uid} onChange={e => setUid(e.target.value)} placeholder="https://space.bilibili.com/…" required /></label>
      <label>{tr("显示名称（可选）")}<input value={label} onChange={e => setLabel(e.target.value)} placeholder={tr("读取后使用实际 UP 主名称")} /></label>
      <label>{tr("直播间链接或房间号（可选）")}<input value={room} onChange={e => setRoom(e.target.value)} placeholder="https://live.bilibili.com/…" /></label>
      {!creator && <div className="form-member"><span>{tr("关联成员（可选）")}</span><Choice label={tr("关联成员")} value={member}
        options={[["none",tr("未关联")], ...data.members.map(item => [item.id, item.name] as [string, string])]} change={setMember} /></div>}
      <label className="check-label"><input type="checkbox" checked={dynamic} onChange={e => setDynamic(e.target.checked)} /> {tr("订阅图文动态")}</label>
      <div className="form-action subscription-action">
        <button className="primary" type="submit" disabled={pending}><Plus size={16} />{creator ? tr("添加 B 站主播") : tr("添加字幕组")}</button>
        {saved && <span className="muted" role="status">{creator ? tr("已订阅，可在成员页加入我推") : tr("已添加字幕组订阅")}</span>}
        {notice && <span className="form-error" role="alert">{notice}</span>}
      </div>
    </form>
  </section>;
}

function YouTubeSubscriptionForm({ run }: { run: SettingsAction }) {
  const [channel, setChannel] = useState("");
  const [pending, setPending] = useState(false);
  const [saved, setSaved] = useState("");
  const [notice, setNotice] = useState("");
  return <section className="panel"><h2>{tr("添加 YouTube 主播")}</h2>
    <form className="form-grid" onSubmit={async event => {
      event.preventDefault();
      setSaved("");
      setNotice("");
      setPending(true);
      let name = "";
      const added = await run(async () => { name = await invoke<string>("add_youtube_channel", { channel }); }, setNotice);
      setPending(false);
      if (added) { setChannel(""); setSaved(name); }
    }}>
      <label className="channel-field">{tr("频道链接、@账号或频道 ID")}<input value={channel} onChange={e => setChannel(e.target.value)}
        placeholder={tr("https://www.youtube.com/@频道名")} required /></label>
      <div className="form-action subscription-action">
        <button className="primary" type="submit" disabled={pending}><Plus size={16} />{pending ? tr("正在读取频道…") : tr("添加 YouTube 主播")}</button>
        {saved && <span className="muted" role="status">{tr("已订阅")} {saved}</span>}
        {notice && <span className="form-error" role="alert">{notice}</span>}
      </div>
    </form>
  </section>;
}

function BiliCollectionForm({ data, run }: { data: Snapshot; run: SettingsAction }) {
  const [url, setUrl] = useState("");
  const [member, setMember] = useState("auto");
  const [pending, setPending] = useState(false);
  const [saved, setSaved] = useState("");
  const [notice, setNotice] = useState("");
  return <section className="panel"><h2>{tr("添加 B 站录播合集")}</h2>
    <form className="form-grid" onSubmit={async event => {
      event.preventDefault();
      setSaved("");
      setNotice("");
      setPending(true);
      let title = "";
      const added = await run(async () => {
        title = await invoke<string>("add_bili_collection", { url: url.trim(), memberId: member === "auto" ? null : member });
      }, setNotice);
      setPending(false);
      if (added) { setUrl(""); setMember("auto"); setSaved(title); }
    }}>
      <label>{tr("合集链接")}<input type="url" value={url} onChange={event => setUrl(event.target.value)}
        placeholder="https://space.bilibili.com/…/lists/…" required /></label>
      <div className="form-member"><span>{tr("关联成员（可选）")}</span><Choice label={tr("合集关联成员")} value={member}
        options={[["auto",tr("自动匹配上传账号")], ...data.members.map(item => [item.id, item.name] as [string, string])]} change={setMember} /></div>
      <div className="form-action subscription-action">
        <button className="primary" type="submit" disabled={pending}><Plus size={16} />{pending ? tr("正在读取合集…") : tr("添加录播合集")}</button>
        {saved && <span className="muted" role="status">{tr("已订阅「{0}」，同步后可在「直播 → 录播」查看",saved)}</span>}
        {notice && <span className="form-error" role="alert">{notice}</span>}
      </div>
    </form>
  </section>;
}

function SourceSettings({ data, save, run, projectSources, initial, initialTerm }: {
  initial:string;initialTerm:string;
  data: Snapshot; save: (settings: Settings) => Promise<boolean>; run: SettingsAction; projectSources: ReactNode;
}) {
  const [rsshub, setRsshub] = useState(data.settings.rsshub);
  const [xFeed, setXFeed] = useState(data.settings.xFeed);
  const [tab,select]=useState(initial==="errors"?"list":initial);
  const [term,query]=useState(initialTerm);
  const [only,filter]=useState(initial==="errors");
  const [feedback,tell]=useState("");
  const sources=data.sources.filter(s=>(!only||s.enabled&&s.error)&&[s.label,s.publisher,s.account,sourceLabels[s.kind]].join(" ").toLowerCase().includes(term.trim().toLowerCase()));
  return <>
    <FilterTabs<string> id="source-section" className="prefs-tabs" label={tr("订阅与来源")} value={tab} change={select}
      items={[["list","订阅状态"],["add","添加账号"],["projects","企划来源"],["advanced","高级连接"]]} />
    {tab==="advanced"&&<section className="panel"><h2>{tr("连接设置")}</h2>
      {data.collector && <div className="source-row">
        <span className={`dot ${data.collector.connected ? "good" : "warn"}`} />
        <div className="source-name">
          <strong>{data.collector.connected ? tr("共享采集服务已连接") : tr("共享采集服务离线")}</strong>
          <span>{data.collector.address}</span>
        </div>
      </div>}
      <form className="form-grid" onSubmit={event => {
        event.preventDefault(); void save({ ...data.settings, rsshub: rsshub.trim(), xFeed: xFeed.trim() }).then(ok=>tell(ok?tr("连接设置已保存"):tr("保存失败，保留上次可用配置")));
      }}>
        <label>{tr("X RSS 模板")}<input value={xFeed} onChange={e => setXFeed(e.target.value)} required /></label>
        <label>{tr("RSSHub 实例")}<input value={rsshub} onChange={e => setRsshub(e.target.value)} required /></label>
        <button className="primary form-action" type="submit">{tr("保存连接设置")}</button>
      </form>
      <p role="status">{feedback}</p>
    </section>}
    {tab==="projects"&&projectSources}
    {tab==="add"&&<>
      <BiliSubscriptionForm data={data} run={run} creator />
      <YouTubeSubscriptionForm run={run} />
      <BiliCollectionForm data={data} run={run} />
      <BiliSubscriptionForm data={data} run={run} creator={false} />
    </>}
    {tab==="list"&&<>
    <section id="subscription-status" className="panel"><h2>{tr("订阅状态")}</h2>
      <p className="muted">{tr("节目表每 2 分钟、B 站开播每 5 分钟、一般订阅每 15 分钟检查。失败后会延长重试间隔。")}</p>
      <div className="workbench-actions"><label className="search-field"><Search size={15}/><input type="search" placeholder={tr("搜索成员或来源")} value={term} onChange={e=>query(e.target.value)}/></label>
        <label><input type="checkbox" checked={only} onChange={e=>filter(e.target.checked)}/> {tr("仅看异常")}</label><button className="secondary" disabled={data.syncing} onClick={()=>void run(()=>invoke("refresh"))}>{tr("刷新订阅")}</button></div>
      {!sources.length&&<p className="muted">{only?tr("当前没有匹配的异常来源"):tr("找不到相应订阅")}</p>}
      {sources.map(source => <SourceRow key={source.id} source={source} data={data}
        toggle={item => void run(() => invoke("set_source_enabled", { id: item.id, enabled: !item.enabled }))} />)}
    </section></>}
  </>;
}

function App({overview}: {overview:boolean}) {
  const wb = useWorkbench();
  const projects = useProjects();
  const [projectTarget, setProjectTarget] = useState<ProjectTarget | null>(null);
  const [rawSnapshot, setData] = useState<Snapshot>();
  const language = useLanguage();
  const data = useMemo(()=>rawSnapshot && localizedSnapshot(rawSnapshot), [rawSnapshot,language]);
  const calendarProjects = useCalendarProjects(projects.data, data?.now ?? 0, data?.members);
  const [savingLive, setSavingLive] = useState(false);
  const [scope, setScope] = useState<Filters>();
  const [view, setView] = useState<View>(overview ? "all" : startupView);
  usePhoneScope(["live","replays","videos","shorts","blackBox"].includes(view)?"video":view==="projects"||view==="calendar"?"shop":"core");
  const [fanTarget,showFan]=useState<FanTarget|null>(null);
  const [person,detail]=useState("");
  const [search,searchFor]=useState<string|null>(null);
  const backStack=useRef<View[]>([]);
  const currentView=useRef(view);
  currentView.current=view;
  const skipRestore=useRef(false);
  useLayoutEffect(()=>{
    if(skipRestore.current){skipRestore.current=false;document.querySelector("main")?.scrollTo(0,0);return}
    return recoverPosition(view);
  },[view]);
  const [group,groupTo]=useState<Group>("general");
  const [focusMember,focus]=useState("");
  const [addingSource,addSource]=useState(false);
  const [guide,showGuide]=useState(false);
  const lastMaterialId=localStorage.getItem("hb-material");
  const lastMaterial=wb.data.materials.find(m=>m.id===lastMaterialId&&m.stage!=="done");
  const selectedMember=data?.members.find(m=>m.id===person);
  useEffect(()=>{
    if(!localStorage.getItem("hb-welcome")) void desktop("status").then(v=>{
      if(v?.fresh)showGuide(true);
      else if(v)localStorage.setItem("hb-welcome","done");
    }).catch(()=>{});
  },[]);
  useEffect(()=>{if(!["settings","blackBox"].includes(view))localStorage.setItem("hb-last",view)},[view]);
  const [error, setError] = useState("");
  const [reloadError,setReloadError] = useState("");
  const [offline, setOffline] = useState(!navigator.onLine);
  const [savingBookmark, setSavingBookmark] = useState(false);
  const request = useRef(0);
  const applied = useRef(0);
  const reload = useCallback(async () => {
    const id = ++request.current;
    const snapshot = await invoke<Snapshot>("snapshot");
    if (id > applied.current) {
      if (!applied.current) rotateOnOpen(snapshot);
      applied.current = id;
      setReloadError("");
      setData(snapshot);
    }
  }, []);
  const run = useCallback<SettingsAction>(async (work, displayError = setError) => {
    setError("");
    try { await work(); }
    catch (error) { displayError(errorText(error)); return false; }
    // A write has already committed. A lost read response must not prompt the
    // user to submit it again, or revert a successfully updated form.
    try { await reload(); }
    catch (e) { setReloadError(errorText(e)); }
    return true;
  }, [reload]);
  const liveControls: LiveControls = {
    items: data?.calendarLives ?? [],
    saving: savingLive,
    set: async (live, follow) => {
      setSavingLive(true);
      try {
        await run(() => invoke("set_calendar_live", { live, follow }));
      } finally {
        setSavingLive(false);
      }
    },
  };
  const revision = data?.settingsRevision;
  const save = useCallback((settings: Settings) =>
    run(() => invoke("save_settings", { settings, expectedRevision: revision })), [run, revision]);
  const open = useCallback((url: string) => {
    void openUrl(url).catch(error => setError(errorText(error)));
  }, []);
  const savedBookmarks = useMemo(() => new Set(data?.bookmarks.map(item => item.id)), [data?.bookmarks]);
  const bookmarks: BookmarkControls = {
    saved: savedBookmarks,
    pending: savingBookmark,
    set: async (id, saved) => {
      setSavingBookmark(true);
      let written = false;
      try {
        await run(async () => {
          await invoke("set_bookmark", { id, saved });
          written = true;
        });
        return written;
      }
      finally { setSavingBookmark(false); }
    },
  };
  const { switchPage, stop: stopMotion } = useSidebarMotion();
  const changeView = (value: View, animate = false, back = false) => {
    const commit = () => {
      const current=currentView.current;
      if(current!==value){
        keepPosition(current);
        if(!back)backStack.current=[...backStack.current.slice(-29),current];
      }
      wb.clearDestination();
      setScope(undefined);
      setView(value);
      if(value!=="fan")showFan(null);
      setProjectTarget(null);
      setError("");
      document.querySelector("main")?.scrollTo({ top: 0 });
    };
    if (animate) return switchPage(commit);
    stopMotion();
    commit();
  };
  useDeviceBack(()=>{
    if(projectTarget && view==="projects"){setProjectTarget(null);return true}
    if(view==="settings" && group!=="general"){groupTo("general");focus("");addSource(false);return true}
    const last=backStack.current.pop();
    if(last){changeView(last,false,true);return true}
    if(view!=="all"){changeView("all",false,true);return true}
    return false;
  });
  const preferences=(g:Group,id="")=>{detail("");focus(id);addSource(false);groupTo(g);changeView("settings")};
  useEffect(()=>{
    const enter=(ev:Event)=>{detail(""); searchFor(null); showFan((ev as CustomEvent<FanTarget>).detail);changeView("fan")};
    window.addEventListener("holo-fan",enter);
    return ()=>window.removeEventListener("holo-fan",enter)
  });
  const finishGuide=(page:View)=>{showGuide(false);localStorage.setItem("hb-welcome","done");changeView(page)};
  useEffect(()=>{
    const tray=listen<string>("tray-open",({payload})=>{
      if(payload==="inbox"||payload==="downloads"){wb.go(payload==="inbox"?{view:"favorites"}:{view:"materials",downloads:true})}
      else if(payload!=="show")preferences(payload==="notifications"?"notifications":"general");
    }).catch(()=>()=>{});
    const key=(e:KeyboardEvent)=>{
      if(!(isWindows()?e.ctrlKey:e.metaKey)||e.isComposing||document.querySelector("dialog[open]"))return;
      if(e.key.toLowerCase()==="k"){e.preventDefault();searchFor("");return}
      if(e.key==="["){e.preventDefault();const v=backStack.current.pop();if(v)changeView(v,false,true);return}
      if(e.key===","){e.preventDefault();preferences("general")}
      if(e.key==="f"){const field=document.querySelector<HTMLInputElement>("main .search-field input, main input[type=search]");if(field){e.preventDefault();field.focus();field.select()}}
    };
    const history=(e:Event)=>searchFor((e as CustomEvent<string>).detail);
    window.addEventListener("history-query",history);
    window.addEventListener("keydown",key);
    return ()=>{void tray.then(stop=>stop());window.removeEventListener("keydown",key);window.removeEventListener("history-query",history)};
  },[]);
  const openProject = useCallback((target: ProjectTarget) => {
    stopMotion();
    searchFor(null);detail("");
    if(currentView.current!=="projects"){keepPosition(currentView.current);skipRestore.current=true;backStack.current=[...backStack.current.slice(-29),currentView.current]}
    setProjectTarget(target);
    setView("projects");
    setError("");
    document.querySelector("main")?.scrollTo({top:0});
  }, [stopMotion]);
  useEffect(() => {
    const subscription = listen<ProjectTarget>("project-open", event => {
      openProject(event.payload);
      void projects.refresh();
    }).catch(() => () => {});
    return () => { void subscription.then(stop => stop()); };
  }, [openProject, projects.refresh]);
  useEffect(() => {
    if (!wb.destination) return;
    stopMotion();
    if(currentView.current!==wb.destination.view){keepPosition(currentView.current);skipRestore.current=true;backStack.current=[...backStack.current.slice(-29),currentView.current]}
    searchFor(null);detail("");
    setView(wb.destination.view);
    setError("");
    document.querySelector("main")?.scrollTo({ top: 0 });
  }, [wb.destination, stopMotion]);
  const reopen = useEffectEvent(() => { if (data) rotateOnOpen(data) });
  useEffect(() => {
    const reopens = listen("main-reopened", () => reopen()).catch(() => () => {});
    const update = () => void reload().catch(error => setReloadError(errorText(error)));
    update();
    const subscription = listen("sync-changed", update).catch(() => () => {});
    const timer = window.setInterval(update, 30_000);
    let reconnectTimer:number|undefined;
    let resumed=0;
    const wentOnline = () => {
      setOffline(false);
      clearTimeout(reconnectTimer);
      reconnectTimer=window.setTimeout(()=>{
        if (!navigator.onLine) return;
        if (resumed && Date.now()-resumed<60_000) {update();return}
        resumed=Date.now();
        void invoke("refresh",{reconnect:true}).catch(()=>{}).finally(update);
      }, 1600);
    };
    const wentOffline = () => {clearTimeout(reconnectTimer);setOffline(true);};
    // A suspended WebView can miss network transitions and sync events.
    // Reload from local storage on return. Coalesce real network retries.
    let suspendedAt=0;
    const onVisibility=()=>{
      if(document.hidden){
        suspendedAt=Date.now();
        return;
      }
      if(!suspendedAt)return;
      const away=Date.now()-suspendedAt;
      suspendedAt=0;
      update();
      if(!navigator.onLine)wentOffline();
      else if(away>=120_000)wentOnline();
    };
    if(isMobile())document.addEventListener("visibilitychange",onVisibility);
    window.addEventListener("offline", wentOffline);
    window.addEventListener("online", wentOnline);
    return () => {
      void subscription.then(unlisten => unlisten());
      void reopens.then(unlisten => unlisten());
      clearInterval(timer);
      window.removeEventListener("offline", wentOffline);
      clearTimeout(reconnectTimer);
      window.removeEventListener("online", wentOnline);
      document.removeEventListener("visibilitychange",onVisibility);
    };
  }, [reload, run]);
  const retryRead=()=>void reload().catch(e=>setReloadError(errorText(e)));
  if (!data) return <div className="startup"><img src={appIcon} alt="" /><h1>Holo Box</h1><p>{reloadError || error || tr("正在打开本地资料库…")}</p>{(reloadError||error) && <button className="secondary" onClick={retryRead}>{tr("重试读取")}</button>}</div>;
  const projectPage = view === "projects";
  const workspacePage = view === "materials" || view === "favorites";
  const localPage = ["members","bookmarks","settings","materials","favorites","blackBox"].includes(view);
  const syncing = view==="fan"?false:projectPage ? projects.scanning : !localPage && data.syncing;
  const relevant = scopedSources(view, data.sources, scope, data.settings.favorites);
  const enabled = relevant.filter(s=>s.enabled);
  const delayed = projectPage ? Number(!!projects.data?.health.error) : enabled.filter(s=>s.error || (s.lastSuccess && data.now - s.lastSuccess > 2*s.interval+60)).length;
  const lastSuccess = projectPage ? projects.data?.health.lastSuccess : Math.max(0,...enabled.map(s=>s.lastSuccess??0));
  const status = view==="fan" ? tr("二创来源") : localPage ? "" : projectPage && delayed ? tr("企划来源延迟")+(lastSuccess?tr(" · 上次成功 ")+relative(lastSuccess,data.now):"") : delayed ? tr("{0} 个来源延迟{1}", delayed, enabled.length===1 && lastSuccess ? tr(" · 上次成功 ")+relative(lastSuccess,data.now) : "")
    : !projectPage && !enabled.length ? (relevant.length ? tr("来源已暂停") : tr("没有匹配来源"))
    : lastSuccess ? tr("最近更新 · {0}", relative(lastSuccess,data.now)) : tr("等待首次同步");
  const tabs = view === "live" || view === "replays" ? liveTabs : view === "videos" || view === "shorts" ? videoTabs
    : view === "tweets" || view === "dynamics" ? postTabs : null;
  return <div className="app" data-page={view}>
    <DevicePulse reload={reload} appearance={appearance}/>
    <Sidebar data={data} view={view} setView={(v,a)=>{if(v==="settings"){focus("");addSource(false);groupTo(a===undefined?"sources":"general")}changeView(a===false?currentView.current:lastTab(v),a)}} />
    {search!==null && <HistorySearch data={data} projects={projects.data?.projects??[]} seed={search} close={()=>searchFor(null)} member={detail} project={id=>openProject({projectId:id})} navigate={changeView}
      row={a=><ActivityRow key={a.id} activity={a} member={data.members.find(m=>m.id===a.memberIds[0])} now={data.now} select={()=>open(a.url)} bookmarks={bookmarks}/>}/>}
    {selectedMember && <MemberDetail key={person} data={data} member={selectedMember} save={save} run={run} bookmarks={bookmarks} liveControls={liveControls} open={open} close={()=>detail("")} preferences={g=>preferences(g,person)}
      relatedProjects={(projects.data?.projects??[]).filter(p=>[...(p.talents??[]),...p.sessions.flatMap(s=>[...s.participants,...s.streams.map(link=>link.memberId)])].some(name=>name&&[person,selectedMember.name,selectedMember.japanese,selectedMember.roman,...selectedMember.aliases??[]].includes(name)))}
      showProject={id=>openProject({projectId:id})}/>}
    <main tabIndex={-1}>
      <div className="main-content">
        <header className="page-header"><div>
          <h1>{tr(views[view].title)}</h1>
          {view === "all" && <p>{day(data.now)}</p>}
        </div>
          <div className="header-actions">
            <button className="secondary global-button" title={isMobile()?tr("全局搜索"):isWindows()?tr("搜索全部内容（Ctrl+K）"):tr("搜索全部内容（⌘K）")} aria-label={tr("全局搜索")} onClick={()=>searchFor("")}><Search size={17}/><kbd>{isWindows()?"Ctrl K":"⌘ K"}</kbd></button>
          {view !== "calendar" && <>
            {data.collector && !data.collector.connected
              ? <span className="muted"><WifiOff size={16} /> {tr("采集服务离线 · 本机缓存")}</span>
              : offline ? <span className="muted"><WifiOff size={16} /> {tr("离线")}</span> :
              <span className="muted">{status}</span>}
            <button className="secondary header-refresh" aria-label={syncing?tr("同步中"):projectPage?tr("刷新企划"):localPage?tr("重新读取"):tr("刷新来源")} onClick={() => void run(async () => {
              if(view==="fan") {window.dispatchEvent(new Event("fan-refresh"));}
              else if (localPage) { await wb.refresh(); } else if (projectPage) {
                await projects.rescan();
              } else {
                await invoke("refresh");
                if (view === "all") void projects.refresh();
              }
            })} disabled={syncing}>
              <RefreshCw size={16} className={syncing ? "spin" : ""} />{syncing ? tr("同步中") : projectPage ? tr("刷新企划") : localPage ? tr("重新读取") : tr("刷新来源")}
            </button>
          </>}</div>
        </header>
        <UpdateNotice hidden={guide||view==="settings"&&group==="help"} open={()=>preferences("help")}/>
        {error && <div className="notice error" role="alert"><Bell size={16} />{error}<button aria-label={tr("关闭提示")} onClick={() => setError("")}><Close size={16} /></button></div>}
        {reloadError && <div className="notice error" role="alert">{tr("暂时无法读取最新数据，正在显示上次内容。")} {reloadError}
          <button className="secondary" onClick={retryRead}>{tr("重试读取")}</button></div>}
        {(workspacePage || view === "settings") && wb.readError && <div className="notice error" role="alert">{wb.readError}
          <button className="secondary" onClick={()=>void wb.refresh()}>{tr("重试读取")}</button></div>}
        {(wb.error || wb.feedback) && <div className={`notice ${wb.error ? "error" : ""}`} role={wb.error ? "alert" : "status"}>
          {wb.error || wb.feedback}<button aria-label={tr("关闭素材提示")} onClick={wb.clear}><Close size={16} /></button>
        </div>}
        {view==="all" && !guide && lastMaterial && <button className="resume-link" onClick={()=>wb.go({view:"materials",materialId:lastMaterial.id})}>
          <strong>{tr("继续上次素材")}</strong><span>{lastMaterial.source.title}</span><ArrowUpRight size={15}/></button>}
        {guide && view==="all"&&<section className="welcome">
          <div><small>{tr("欢迎使用 Holo Box")}</small><h2>{tr("从喜欢的成员开始")}</h2>
          <p>{tr("爱心加入我推，书签收藏作品。也可以直接浏览全箱活动，稍后再选。")}</p><LanguagePicker compact/></div>
          <div className="workbench-actions"><button className="primary" onClick={()=>finishGuide("members")}><Heart size={15}/>{tr("选择我推")}</button><button className="secondary" onClick={()=>finishGuide("all")}>{tr("先看全部活动")}</button>
          <button className="subtle" onClick={()=>{finishGuide("settings");groupTo("sources");addSource(true)}}>{tr("添加其他主播")}</button></div></section>}
        {view === "members" ? <MembersView data={data} save={save} open={open} detail={detail} preferences={preferences} />
          : view === "settings" ? <Preferences data={data} focusMember={focusMember} initial={group} change={g=>{groupTo(g);addSource(false);focus("")}} browse={()=>changeView("members")} guide={()=>{showGuide(true);changeView("all")}}
              sources={q=>{
                const initial=/添加|新增|主播|字幕[组組]|合集|[账帳][号號]|add|streamer|sub team|series|account|追加|アカウント|シリーズ|配信者|チーム/i.test(q)?"add":/企[划劃画]|event/i.test(q)?"projects":/异常|異常|error|エラー/i.test(q)?"errors":/RSS|高[级級]|模板|テンプレート|詳細|advanced|template/i.test(q)?"advanced":addingSource?"add":"list";
                return <SourceSettings key={initial+focusMember} initial={initial} initialTerm={data.members.find(m=>m.id===focusMember)?.name??""} data={data} save={save} run={run} projectSources={<><button className="secondary" onClick={()=>{showFan({settings:true});changeView("fan")}}><Clapperboard size={15}/>{tr("二创作者与公开话题")}</button><ProjectSources store={projects} snapshot={data} /></>} />
              }}/>
          : view === "fan" ? <FanPage target={fanTarget} data={data} open={open} bookmarks={bookmarks}/>
          : view === "bookmarks" ? <BookmarksView data={data} open={open} bookmarks={bookmarks} />
          : view === "materials" ? <MaterialsView snapshot={data} />
          : view === "calendar" ? <CalendarView liveControls={liveControls} members={data.members} favorites={data.settings.favorites} open={open}
              projectDays={calendarProjects} openProject={openProject} />
          : view === "projects" ? <ProjectsView store={projects} snapshot={data} open={open} target={projectTarget}
              select={openProject} clear={() => setProjectTarget(null)} />
          : view === "blackBox" ? <BlackBox data={data} open={open}/>
          : view === "favorites" ? <FavoritePage data={data} browse={() => changeView("members")} />
          : tabs ? <>
            <ViewTabs<View> value={view} tabs={tabs} label={tr("{0}页面", tr(views[view].title))} prefix="media" change={changeView} />
            <div id="media-panel" role="tabpanel" aria-labelledby={`media-tab-${view}`}>
              <FeedView scope={setScope} key={view} liveControls={liveControls} data={data} view={view} changeView={changeView} save={save} open={open} bookmarks={bookmarks} />
            </div>
          </> : <FeedView scope={setScope} key={view} liveControls={liveControls} data={data} view={view} changeView={changeView} save={save} open={open} bookmarks={bookmarks}
              projectSummary={view === "all" && <ProjectSummary data={projects.data} now={data.now} select={openProject}
                browse={() => changeView("projects")} />} />}
      </div>
    </main>
  </div>;
}

class AppBoundary extends Component {
  state = {failed:false, overview:false};
  static getDerivedStateFromError() { return {failed:true}; }
  render() {
    const {failed,overview}=this.state;
    if(!failed) return <WorkbenchProvider><App overview={overview}/>{!isMac()&&<PortablePlayer/>}</WorkbenchProvider>;
    return <section className="startup" role="alert">
      <img src={appIcon} alt="" /><h1>{tr("界面加载失败")}</h1>
      {!overview && <button className="primary" onClick={()=>this.setState({failed:false,overview:true})}>{tr("返回活动总览")}</button>}
      <button className="secondary" onClick={()=>location.reload()}>{tr("重新载入")}</button>
    </section>;
  }
}

type LaunchIssue = "recovery" | "collector" | "database";
function LaunchHelp({issue}:{issue:LaunchIssue}) {
  const [kind,update]=useState(issue);
  const [busy,check]=useState(false);
  async function retry() {
    check(true);
    try {
      const problem=await invoke<LaunchIssue|null>("startup_check",{retry:true});
      if(!problem) {location.reload();return}
      update(problem);
    } catch {update("database")}
    finally {check(false)}
  }
  return <section className="startup launch-help" role="alert">
    <img src={appIcon} alt="" />
    <h1>{kind==="collector"?tr("无法读取采集服务配置"):kind==="recovery"?tr("资料库尚未通过启动检查"):tr("暂时无法打开资料库")}</h1>
    <p>{kind==="collector"?tr("请检查 collector.json 是否可读，恢复原配置后再重试。应用没有切换到空白资料库。")
       :tr("请检查可用空间，确认设备已解锁后重试。请保留应用和已有备份，避免卸载或清空数据。")}</p>
    <button disabled={busy} className="primary" onClick={()=>void retry()}>{busy?tr("正在打开本地资料库…"):tr("重试读取")}</button>
  </section>;
}

async function start() {
  const root = createRoot(document.getElementById("root")!);
  // Leave a useful first frame in place until the native bridge and
  // recovery checks respond. Do not mount an uninitialized data store.
  const stage = document.querySelector<HTMLProgressElement>("#boot-stage");
  const retry = document.querySelector<HTMLAnchorElement>(".boot-retry");
  if (stage) stage.value=2;
  if (retry) {
    try {activateLanguage(initialLanguage(localStorage.getItem("hb-language"),navigator.language,!!localStorage.getItem("hb-welcome")))}
    catch {activateLanguage(initialLanguage(null,navigator.language,false))}
    retry.setAttribute("aria-label",tr("重新载入"));
    retry.onclick=(e)=>{e.preventDefault();location.reload()};
  }
  await initDevice();
  if (stage) stage.value=3;
  let interrupted = false;
  if (isTauri()) {
    const issue=await invoke<LaunchIssue|null>("startup_check",{retry:false}).catch(()=>"database" as const);
    if(issue){
      try { appearance(); await bootLanguage(false) }
      catch { console.warn("Unable to load recovery preferences") }
      root.render(<LaunchHelp issue={issue}/>);
      return;
    }
    try {
      if (stage) stage.value=4;
      const pending = await invoke<{stamp:string;prefs:Record<string,string>}|null>("personal_data",{action:"pending-interface"});
      if (pending?.stamp && pending.prefs) {
        restoreInterface(localStorage, pending.prefs);
        await invoke("personal_data",{action:"finish-interface",id:pending.stamp});
      }
    } catch { interrupted = true; }
  }
  try { appearance(); await bootLanguage(); }
  catch { console.warn("Using the default appearance and language"); }
  if (stage) stage.value=5;
  const mount = () => root.render(<StrictMode><AppBoundary /></StrictMode>);
  if (interrupted) {
    root.render(<section className="startup" role="alert">
      <h1>Holo Box</h1><p>{tr("尚未恢复界面偏好。已保留备份，请检查可用空间并重试。")}</p>
      <button className="primary" onClick={()=>location.reload()}>{tr("重试读取")}</button>
      <button className="subtle" onClick={mount}>{tr("本次使用原有偏好")}</button>
    </section>);
  } else mount();
}
void start();
