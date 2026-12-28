export type Platform = "x" | "youtube" | "bilibili";
export type FeedPage = "all" | "favorites" | "live" | "replays" | "tweets" | "dynamics" | "videos" | "shorts";
export type View = FeedPage | "fan" | "bookmarks" | "materials" | "members" | "calendar" | "projects" | "settings" | "blackBox";

export interface Member {
  id: string;
  name: string;
  japanese: string;
  aliases?: string[];
  roman: string;
  group: string;
  avatar: string;
  profile: string;
  x: string | null;
  youtube: string | null;
  bilibili: string | null;
}

export interface Activity {
  id: string;
  platform: Platform;
  kind: "post" | "video" | "short" | "live" | "dynamic";
  memberIds: string[];
  title: string;
  summary: string;
  linkedYoutubeIds?: string[];
  url: string;
  thumbnail: string | null;
  publisher: string;
  role: "official" | "creator" | "fan";
  publishedAt: number;
  dateUnknown: boolean;
  youtubeVideoVerified?: boolean;
  youtubeReplayVerified?: boolean;
  receivedAt: number;
  liveStatus: "upcoming" | "live" | "ended" | null;
  statusAt: number | null;
}

export interface Translation {
  text: string;
  source_lang: string;
  target_lang: string;
}

export interface Source {
  id: string;
  kind: string;
  memberId: string | null;
  label: string;
  publisher?: string;
  account: string;
  role: string;
  enabled: boolean;
  interval: number;
  lastSuccess: number | null;
  error: string | null;
  via?: string;
  nextPoll: number;
}

export interface Filters {
  platform: string;
  kind: string;
  member: string;
  role: string;
  favoritesOnly: boolean;
}

export interface Preset extends Filters {
  id: string;
  name: string;
}

export interface Settings {
  favorites: string[];
  xFeed: string;
  rsshub: string;
  rsshubBackup?: string|null;
  feedProxyPort?: number;
  presets: Preset[];
}

export type CalendarLive = Pick<Activity, "id" | "title" | "url" | "memberIds" | "publishedAt">;

export interface Snapshot {
  calendarLives?: CalendarLive[];
  lost?: { activity: Activity; reason: "private" | "removed"; confirmedAt: number }[];
  members: Member[];
  activities: Activity[];
  bookmarks: Activity[];
  shortCatalog: Activity[];
  sources: Source[];
  settings: Settings;
  settingsRevision: number;
  collector: { address: string; connected: boolean } | null;
  syncing: boolean;
  now: number;
}
