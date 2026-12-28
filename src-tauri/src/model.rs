use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Member {
    pub id: String,
    pub name: String,
    pub japanese: String,
    pub roman: String,
    pub group: String,
    pub avatar: String,
    pub profile: String,
    pub aliases: Vec<String>,
    pub x: Option<String>,
    pub youtube: Option<String>,
    pub bilibili: Option<String>,
    pub room: Option<String>,
}

impl Member {
    pub fn custom(
        platform: &str,
        account: &str,
        name: String,
        profile: String,
        avatar: String,
    ) -> Self {
        Self {
            id: format!("custom:{platform}:{account}"),
            name,
            japanese: String::new(),
            roman: String::new(),
            group: "自订主播".into(),
            avatar,
            profile,
            aliases: Vec::new(),
            x: None,
            youtube: (platform == "youtube").then(|| account.into()),
            bilibili: (platform == "bilibili").then(|| account.into()),
            room: None,
        }
    }

    pub fn matches_schedule_name(&self, name: &str) -> bool {
        name == self.japanese
            || name.eq_ignore_ascii_case(&self.roman)
            || self
                .aliases
                .iter()
                .any(|alias| alias.eq_ignore_ascii_case(name))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Source {
    pub id: String,
    pub kind: String,
    pub member_id: Option<String>,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    pub account: String,
    pub role: String,
    pub enabled: bool,
    pub interval: i64,
    pub last_success: Option<i64>,
    pub last_attempt: Option<i64>,
    pub error: Option<String>,
    #[serde(default, skip_serializing_if="Option::is_none")]
    pub via: Option<String>,
    pub failures: u32,
    pub next_poll: i64,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub shorts_checked_at: Option<i64>,
    #[serde(default)]
    pub latest_youtube_upload: Option<String>,
    #[serde(default)]
    pub replays_checked_at: Option<i64>,
}

impl Source {
    pub fn new(
        kind: &str,
        member_id: Option<String>,
        label: &str,
        account: &str,
        role: &str,
    ) -> Self {
        let interval = match kind {
            "schedule" => 120,
            "biliLive" => 300,
            _ => 900,
        };
        Self {
            id: format!("{kind}:{account}"),
            kind: kind.into(),
            member_id,
            label: label.into(),
            publisher: None,
            account: account.into(),
            role: role.into(),
            enabled: true,
            interval,
            last_success: None,
            last_attempt: None,
            error: None,
            via: None,
            failures: 0,
            next_poll: 0,
            manual: false,
            shorts_checked_at: None,
            latest_youtube_upload: None,
            replays_checked_at: None,
        }
    }

    pub fn platform(&self) -> &'static str {
        match self.kind.as_str() {
            "x" => "x",
            "youtube" | "schedule" => "youtube",
            _ => "bilibili",
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub id: String,
    pub platform: String,
    pub kind: String,
    pub member_ids: Vec<String>,
    pub title: String,
    pub summary: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub linked_youtube_ids: Vec<String>,
    pub url: String,
    pub thumbnail: Option<String>,
    pub publisher: String,
    pub role: String,
    pub published_at: i64,
    #[serde(default)]
    pub date_unknown: bool,
    #[serde(default)]
    pub youtube_video_verified: bool,
    #[serde(default)]
    pub youtube_replay_verified: bool,
    pub received_at: i64,
    pub live_status: Option<String>,
    pub status_at: Option<i64>,
    pub room: Option<String>,
}

impl Activity {
    pub fn is_youtube_video_pending(&self) -> bool {
        self.platform == "youtube" && self.kind == "video" && !self.youtube_video_verified
    }

    pub fn is_replay(&self) -> bool {
        self.kind == "live" && self.live_status.as_deref() == Some("ended")
            && ((self.platform == "youtube" && self.youtube_replay_verified)
                || self.url.starts_with("https://www.bilibili.com/video/"))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Translation {
    pub text: String,
    pub source_lang: String,
    #[serde(default)]
    pub target_lang: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub favorites: Vec<String>,
    pub x_feed: String,
    pub rsshub: String,
    pub rsshub_backup: Option<String>,
    pub feed_proxy_port: u16,
    pub presets: Vec<Preset>,
}

pub const FXTWITTER_FEED: &str = "https://fxtwitter.com/{handle}/feed.xml";
pub const DEFAULT_X_FEED: &str = "https://rss.materium.io/twitter/user/{handle}";

impl Default for Settings {
    fn default() -> Self {
        Self {
            favorites: Vec::new(),
            x_feed: DEFAULT_X_FEED.into(),
            rsshub: "https://rss.materium.io".into(),
            rsshub_backup: None,
            feed_proxy_port: 0,
            presets: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preset {
    pub id: String,
    pub name: String,
    pub favorites_only: bool,
    pub platform: String,
    pub kind: String,
    pub member: String,
    pub role: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BiliAccount {
    pub uid: String,
    pub label: String,
    pub member_id: Option<String>,
    pub room: Option<String>,
    pub dynamic: bool,
    #[serde(default)]
    pub creator: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CollectorStatus {
    pub address: String,
    pub connected: bool,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calendar_lives: Vec<crate::calendar::Live>,
    #[serde(default)]
    pub lost: Vec<crate::lost::Lost>,
    pub members: Vec<Member>,
    pub activities: Vec<Activity>,
    #[serde(default)]
    pub bookmarks: Vec<Activity>,
    pub short_catalog: Vec<Activity>,
    pub sources: Vec<Source>,
    pub settings: Settings,
    #[serde(default)]
    pub settings_revision: u64,
    #[serde(default)]
    pub collector: Option<CollectorStatus>,
    pub syncing: bool,
    pub audit_started: i64,
    pub now: i64,
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}
