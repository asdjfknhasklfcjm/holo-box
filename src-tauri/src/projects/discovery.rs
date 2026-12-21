// Only trusted sources with a usable schedule or a confirmed shop listing enter the feed.
use super::*;
pub(super) mod geekjack;
use crate::model::{Member, Source};
use chrono::{Datelike, TimeZone};
use regex::Regex;
use std::sync::LazyLock;

const DAY: i64 = 86400;
fn jst() -> FixedOffset {
    FixedOffset::east_opt(9 * 3600).unwrap()
}
fn local(stamp: i64) -> DateTime<FixedOffset> {
    jst()
        .timestamp_opt(stamp, 0)
        .single()
        .unwrap_or_else(|| jst().timestamp_opt(0, 0).unwrap())
}
fn at(stamp: i64) -> When {
    let t = local(stamp);
    When {
        day: t.date_naive().to_string(),
        time: t.format("%H:%M").to_string(),
        offset: "+09:00".into(),
    }
}
fn active(when: &When, stamp: i64) -> bool {
    when.timestamp().map_or_else(
        || !when.day.is_empty() && when.day >= at(stamp).day,
        |t| t > stamp,
    )
}
fn normalize(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            '　' => ' ',
            '⽇' => '日',
            _ => c,
        })
        .collect::<String>()
        .to_lowercase()
}
fn contains(text: &str, options: &[&str]) -> bool {
    options.iter().any(|pattern| text.contains(pattern))
}
fn names(text: &str, members: &[Member]) -> Vec<String> {
    let text = normalize(text);
    members
        .iter()
        .filter(|m| m.group != "官方")
        .filter(|m| {
            [&m.japanese, &m.roman, &m.name]
                .into_iter()
                .any(|name| name.chars().count() >= 3 && text.contains(&normalize(name)))
        })
        .map(|m| m.id.clone())
        .collect()
}
pub(super) fn classify(p: &mut Project) {
    if !p.section.is_empty() {
        return;
    }
    let cast = p
        .sessions
        .iter()
        .flat_map(|s| s.participants.iter())
        .collect::<BTreeSet<_>>();
    p.section = if p.featured || cast.len() != 1 {
        "group"
    } else {
        "solo"
    }
    .into();
}
fn session(id: &str, title: &str, when: When, cast: Vec<String>, url: &str) -> Session {
    Session {
        id: id.into(),
        title: title.into(),
        when,
        participants: cast,
        streams: vec![],
        status: "scheduled".into(),
        source_url: url.into(),
    }
}
fn new_item(title: &str, url: &str, cover: &str) -> Project {
    blank_project(&Article {
        url: url.into(),
        title: title.chars().take(230).collect(),
        cover: cover.into(),
        text: String::new(),
        related: vec![],
        checked_at: 0,
    })
}
fn update(db: &Connection, mut p: Project, stamp: i64) -> Result<()> {
    validate(&mut p)?;
    if let Some(old) = get_project(db, &p.id)? {
        p.changes = old.changes.clone();
        p.revision = old.revision;
        p.updated_at = old.updated_at;
        if encode(&old)? == encode(&p)? {
            return Ok(());
        }
        let details = differences(&old, &p);
        if !details.is_empty() {
            p.changes.push(Change {
                at: stamp,
                url: p.official_url.clone(),
                note: details.join("\n"),
            });
        }
        if p.changes.len() > 30 {
            p.changes.drain(..p.changes.len() - 30);
        }
    }
    p.updated_at = stamp;
    p.revision += 1;
    db.execute(
        "INSERT INTO projects VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data",
        params![p.id, encode(&p)?],
    )
    .map_err(err)?;
    Ok(())
}

// Dates are accepted only in the context of the event, never from page publication dates.
static DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?:(20[0-9]{2})[年/.-]\s*)?([0-9]{1,2})[月/]\s*([0-9]{1,2})日?(?:\s*\([^)]{1,8}\))?",
    )
    .unwrap()
});
static TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*[:・]?\s*([0-9]{1,2})(?:[:時]([0-9]{2})分?|時)").unwrap());
// Only normalize month-name dates with an explicit year. A wall clock needs a
// named zone as well. English pages often include both a local time and JST.
static EN_DATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"\b(january|february|march|april|may|june|july|august|september|october|november|december)\s+(\d{1,2})(?:st|nd|rd|th)?[,]?\s+(20\d\d)\b(?:\s*(?:at\s*)?(\d{1,2}):(\d\d)\s*(am|pm)?\s*\(?jst\)?)?"
).unwrap()
});
fn international_dates(text: &str) -> std::borrow::Cow<'_, str> {
    EN_DATE.replace_all(text, |cap: &regex::Captures| {
        let month = NaiveDate::parse_from_str(&format!("01 {} 2000", &cap[1]), "%d %B %Y")
            .unwrap()
            .month();
        let mut day = format!("{}年{}月{}日", &cap[3], month, &cap[2]);
        if let Some(hour) = cap.get(4) {
            let mut h = hour.as_str().parse::<u32>().unwrap_or(99);
            if let Some(period) = cap.get(6) {
                if !(1..=12).contains(&h) {
                    return day;
                }
                h = h % 12 + if period.as_str() == "pm" { 12 } else { 0 };
            }
            day.push_str(&format!(" {h:02}:{}", &cap[5]));
        }
        // Prevent the generic Japanese parser from assuming JST for a local clock.
        day + ";"
    })
}
fn dates(text: &str, reference: i64, require_year: bool) -> Vec<When> {
    let mut found = Vec::new();
    visit_dates(text, reference, require_year, |_, when| {
        if !found.contains(&when) {
            found.push(when);
        }
    });
    found
}

// Keep explicit show names next to their dates. Never use the ordinal we
// generate for display (show1, 第 1 场, ...) as evidence of identity.
static SHOW_LABEL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?x)
        (?:^|[\s:;/、・】])
        (?:【([^】]{1,48})】|\[([^\]]{1,48})\]|(
            (?:day|stage|session|show|performance)\s*[-\#]?\s*[a-z0-9]+
            |(?:[a-z]+|[0-9]+)\s*(?:場|场|公演|ステージ)
            |(?:昼|夜|朝|午前|午後)(?:の)?(?:部|公演)
            |第\s*\d+\s*(?:部|公演)|[a-z]
        ))\s*[:・-]?\s*$",
    )
    .unwrap()
});
fn show_dates(text: &str, stamp: i64) -> Vec<(String, When)> {
    let mut rows = Vec::new();
    visit_dates(text, stamp, true, |prefix, when| {
        let name = SHOW_LABEL
            .captures(prefix)
            .and_then(|c| c.iter().skip(1).flatten().next())
            .map(|m| m.as_str().trim().to_ascii_uppercase())
            .unwrap_or_default();
        // Unlike a list of dates, two named performances can start together.
        let row = (name, when);
        if !rows.contains(&row) {
            rows.push(row);
        }
    });
    rows
}
fn visit_dates(text: &str, reference: i64, require_year: bool, mut visit: impl FnMut(&str, When)) {
    let text = international_dates(text);
    let text = text.as_ref();
    let mut previous_end = 0;
    let base = local(reference).date_naive();
    for cap in DATE.captures_iter(text) {
        if require_year && cap.get(1).is_none() {
            continue;
        }
        let whole = cap.get(0).unwrap();
        if text[..whole.start()].ends_with(|c: char| c.is_ascii_digit()) {
            continue;
        }
        let year = cap
            .get(1)
            .and_then(|x| x.as_str().parse().ok())
            .unwrap_or(base.year());
        let month = cap[2].parse().unwrap_or(0);
        let day = cap[3].parse().unwrap_or(0);
        let Some(mut date) = NaiveDate::from_ymd_opt(year, month, day) else {
            continue;
        };
        if cap.get(1).is_none() && base.month() == 12 && month <= 2 {
            let Some(next) = date.with_year(year + 1) else {
                continue;
            };
            date = next;
        }
        let after = text[whole.end()..].chars().take(65).collect::<String>();
        let segment = after
            .split_once("開演")
            .filter(|(prefix, _)| !DATE.is_match(prefix))
            .map_or(after.as_str(), |(_, after)| after);
        let time = TIME
            .captures(segment)
            .map(|t| format!("{:0>2}:{}", &t[1], t.get(2).map_or("00", |m| m.as_str())))
            .unwrap_or_default();
        let when = When {
            day: date.to_string(),
            time,
            offset: "+09:00".into(),
        };
        if when.validate().is_ok() {
            visit(&text[previous_end..whole.start()], when);
            previous_end = whole.end();
        }
    }
}
fn special(text: &str) -> bool {
    contains(
        text,
        &[
            "生誕",
            "誕生日",
            "周年記念",
            "周年ライブ",
            "記念ライブ",
            "記念配信",
            "新衣装お披露目",
            "3dお披露目",
            "3dライブ",
            "3d live",
            "3dlive",
            "3d debut",
            "birthday",
            "anniversary live",
            "anniversary stream",
            "anniversary celebration",
            "大型コラボ",
            "全体ライブ",
            "大型企画",
            "対抗戦",
            "歌謡祭",
            "大会本戦",
            "tournament",
            "特別番組",
            "特番",
            "countdown live",
        ],
    )
}
fn cancelled(text: &str) -> bool {
    contains(
        text,
        &[
            "開催中止",
            "公演中止",
            "配信中止",
            "開催延期",
            "公演延期",
            "配信延期",
            "is cancelled",
            "has been canceled",
            "has been postponed",
        ],
    )
}
fn extract_official(a: &Article, members: &[Member], stamp: i64) -> Option<Project> {
    let title = normalize(&a.title).replace("ホロライブ", "hololive");
    let text = normalize(&a.text);
    if contains(
        &title,
        &[
            "レポート",
            "report",
            "グッズ",
            "ショップ",
            "store",
            "merch",
            "ブース",
            "ポップアップ",
            "振り返り",
            "事後",
            "受注",
            "popup",
            "pop-up",
        ],
    ) || !(special(&title)
        || contains(
            &title,
            &[
                "ライブ",
                "コンサート",
                "公演",
                "concert",
                " live",
                "music stage",
                "fes.",
            ],
        ))
    {
        return None;
    }
    let marked = [
        "開催日時",
        "公演日時",
        "配信日時",
        "公演日程",
        "開催日程",
        "配信日程",
        "開催日 :",
        "開催日:",
        "event date:",
        "date and time:",
        "concert date:",
        "performance date:",
        "will be held on",
        "will take place on",
    ]
    .iter()
    .filter_map(|k| text.split_once(k).map(|(_, body)| body))
    .next();
    let section = [
        "会場 ",
        "▼",
        "チケット",
        "先行抽選",
        "※",
        "ticket",
        "venue:",
    ]
    .iter()
    .fold(marked.unwrap_or(&text), |s, k| {
        s.split_once(k).map_or(s, |(l, _)| l)
    });
    let mut times = show_dates(
        &section
            .chars()
            .take(if marked.is_some() { 260 } else { 180 })
            .collect::<String>(),
        stamp,
    );
    if marked.is_none() {
        let explicit = show_dates(&title, stamp);
        if !explicit.is_empty() {
            times = explicit;
        } else if a.url.contains("/news/")
            && (!contains(section, &["開催", "配信", "開演"]) || times.len() != 1)
        {
            return None;
        }
    }
    if times.is_empty() || times.len() > 8 {
        return None;
    }
    let mut p = blank_project(a);
    p.category = if contains(
        &title,
        &["ライブ", " live", "concert", "公演", "music stage"],
    ) {
        "演唱会"
    } else {
        "特别企划"
    }
    .into();
    let cast = names(&a.title, members);
    p.sessions = times
        .into_iter()
        .enumerate()
        .map(|(i, (name, t))| {
            let title = if name.is_empty() {
                format!("第 {} 场", i + 1)
            } else {
                name
            };
            session(&format!("show{}", i + 1), &title, t, cast.clone(), &a.url)
        })
        .collect();
    if let Some((_, sales)) = text.split_once("配信チケット") {
        if let Some((_, range)) = sales.split_once("受付期間") {
            let period = range.chars().take(115).collect::<String>();
            if period.contains('~') || period.contains('〜') {
                if let Some(end) = dates(&period, stamp, true)
                    .get(1)
                    .filter(|w| !w.time.is_empty())
                {
                    p.deadlines.push(cutoff(Kind::Ticket, end.clone(), &a.url));
                }
            }
        }
        if let Some((_, archive)) = sales.split_once("アーカイブ視聴可能") {
            if let Some(end) = dates(&archive.chars().take(85).collect::<String>(), stamp, true)
                .first()
                .filter(|w| !w.time.is_empty())
            {
                p.deadlines.push(cutoff(Kind::Archive, end.clone(), &a.url));
            }
        }
    }
    classify(&mut p);
    Some(p)
}
fn cutoff(kind: Kind, when: When, url: &str) -> Deadline {
    Deadline {
        id: format!("{kind:?}").to_lowercase(),
        kind,
        title: kind.label().into(),
        when,
        url: url.into(),
        session_id: String::new(),
        source_url: url.into(),
    }
}
fn show_key(s: &Session) -> Option<String> {
    if s.id
        .strip_prefix("show")
        .is_some_and(|n| s.title == format!("第 {n} 场"))
    {
        return None;
    }
    let key = normalize(&s.title).split_whitespace().collect::<String>();
    (!key.is_empty()).then_some(key)
}

// Build a complete bijection before changing anything. A legacy show may
// recover its label only from the last reviewed version at its saved time.
fn match_shows<'a>(
    old: &[Session],
    new: &'a [Session],
    previous: &[Session],
) -> Option<Vec<&'a Session>> {
    if old.len() != new.len() {
        return None;
    }
    if old.len() == 1 {
        return Some(vec![&new[0]]);
    }
    let mut by_name = BTreeMap::new();
    for row in new {
        if by_name.insert(show_key(row)?, row).is_some() {
            return None;
        }
    }
    old.iter()
        .map(|saved| {
            let key = show_key(saved).or_else(|| {
                let mut matches = previous.iter().filter(|r| r.when == saved.when);
                let label = show_key(matches.next()?)?;
                matches.next().is_none().then_some(label)
            })?;
            by_name.remove(&key)
        })
        .collect()
}

pub(super) fn publish_official(db: &mut Connection, members: &[Member], stamp: i64) -> Result<()> {
    // Re-read a linked project before each merge so that multiple language editions cannot overwrite one another.
    let mut items = review_list(db)?;
    items.sort_by_key(|r| !r.article.url.contains("/events/"));
    for item in items {
        let a = item.article;
        if a.checked_at > stamp {
            continue;
        }
        let parsed = extract_official(&a, members, stamp);
        let existing = projects(db)?.into_iter().find(|p| {
            if let Some(id) = &item.project_id {
                return p.id == *id;
            }
            p.sources.contains(&a.url)
                || p.official_url == item.draft.official_url
                || (!p.cover.is_empty()
                    && p.cover == a.cover
                    && parsed.as_ref().is_some_and(|n| {
                        n.sessions
                            .iter()
                            .any(|s| p.sessions.iter().any(|o| o.when.day == s.when.day))
                    }))
        });
        let skip = || {
            db.execute("UPDATE project_sources SET reviewed=data WHERE url=?1 AND project_id IS NULL AND json_extract(data,'$.checkedAt')=?2", params![a.url,a.checked_at]).map_err(err)
        };
        let Some(mut p) = existing.or_else(|| {
            if item.draft.sessions.is_empty() {
                parsed.clone()
            } else {
                Some(item.draft)
            }
        }) else {
            skip()?;
            continue;
        };
        if cancelled(&normalize(&a.title)) {
            p.status = "cancelled".into();
        } else if item.project_id.is_some() {
            if let Some(fresh) = parsed.filter(|_| p.official_url == a.url) {
                let previous = item
                    .previous
                    .as_ref()
                    .filter(|_| {
                        p.sessions.len() > 1 && p.sessions.iter().any(|s| show_key(s).is_none())
                    })
                    .and_then(|old| extract_official(old, members, stamp));
                let Some(matches) = match_shows(
                    &p.sessions,
                    &fresh.sessions,
                    previous.as_ref().map_or(&[], |old| old.sessions.as_slice()),
                ) else {
                    // Don't mark this source reviewed. The existing pending flag
                    // keeps the published times visible and suspends its alerts.
                    continue;
                };
                for (old, new) in p.sessions.iter_mut().zip(matches) {
                    if show_key(old).is_none() && show_key(new).is_some() {
                        old.title.clone_from(&new.title);
                    }
                    if !new.when.time.is_empty() || old.when.day != new.when.day {
                        old.when.clone_from(&new.when);
                    }
                }
                for next in fresh.deadlines {
                    if let Some(old) = p.deadlines.iter_mut().find(|o| {
                        o.kind == next.kind
                            && o.source_url == a.url
                            && o.session_id == next.session_id
                    }) {
                        old.when = next.when;
                    }
                }
            } else if item.previous.as_ref().is_some_and(|old| {
                dates(&normalize(&old.text), stamp, true) != dates(&normalize(&a.text), stamp, true)
            }) {
                // Keep the last known facts when an unstructured change is ambiguous. Old alerts stay suspended.
                continue;
            }
        }
        if p.id.is_empty()
            && (p.status != "scheduled" || !p.agenda().iter().any(|n| active(&n.when, stamp)))
        {
            skip()?;
            continue;
        }
        apply(
            db,
            Edit::Publish {
                url: a.url,
                checked_at: a.checked_at,
                project: Box::new(p),
                note: String::new(),
            },
        )?;
    }
    Ok(())
}

fn posts(db: &Connection, stamp: i64) -> Result<Vec<Activity>> {
    let mut q=db.prepare("SELECT data FROM (SELECT published,data FROM activities WHERE published>=?1 AND id LIKE 'x:%'
     UNION ALL SELECT published,data FROM project_posts WHERE published>=?1 AND NOT EXISTS (SELECT 1 FROM activities a WHERE a.id=project_posts.id)) ORDER BY published DESC LIMIT 5000").map_err(err)?;
    let rows = q
        .query_map([stamp - 45 * DAY], |r| r.get::<_, String>(0))
        .map_err(err)?;
    rows.map(|s| decode(&s.map_err(err)?)).collect()
}
fn verified_post(a: &Activity, members: &[Member]) -> bool {
    a.role == "official"
        && a.kind == "post"
        && !a.date_unknown
        && members.iter().any(|m| {
            a.member_ids.contains(&m.id)
                && m.x.as_ref().is_some_and(|account| {
                    let path = format!("/{}/status/{}", account, a.id.trim_start_matches("x:"));
                    Url::parse(&a.url).is_ok_and(|u| {
                        matches!(
                            u.host_str(),
                            Some("x.com" | "twitter.com" | "www.twitter.com")
                        ) && u.path().eq_ignore_ascii_case(&path)
                    })
                })
        })
}
fn video_ids(p: &Project) -> Vec<String> {
    p.sessions
        .iter()
        .flat_map(|s| &s.streams)
        .filter_map(|s| provider::youtube_id(&Url::parse(&s.url).ok()?))
        .collect()
}
fn tags(title: &str) -> BTreeSet<String> {
    normalize(title)
        .split('#')
        .skip(1)
        .map(|t| {
            t.chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|t| {
            t.chars().count() >= 4
                && ![
                    "hololive",
                    "ホロライブ",
                    "hololiveen",
                    "ホロライブゲーマーズ",
                    "hololiveid",
                    "hololivedev_is",
                    "flowglow",
                    "regloss",
                ]
                .contains(&t.as_str())
        })
        .collect()
}
fn excluded_stream(title: &str) -> bool {
    cancelled(title)
        || contains(
            title,
            &[
                "切り抜き",
                "shorts",
                "同時視聴",
                "振り返り",
                "アーカイブ",
                "watchalong",
                "練習",
                "反省会",
                "お祝いメッセージ",
            ],
        )
}
fn same_stage(a: &Activity, b: &Activity) -> bool {
    // Require matching reciprocal official rosters as well as an event-specific tag.
    a.member_ids.len() >= 3
        && a.member_ids.first() != b.member_ids.first()
        && a.member_ids.len() == b.member_ids.len()
        && a.member_ids.iter().all(|m| b.member_ids.contains(m))
        && (a.published_at - b.published_at).abs() < 2 * 3600
        && at(a.published_at).day == at(b.published_at).day
        && !tags(&a.title).is_disjoint(&tags(&b.title))
}
fn link(a: &Activity) -> Stream {
    Stream {
        title: a.publisher.clone(),
        url: a.url.clone(),
        member_id: a.member_ids.first().cloned().unwrap_or_default(),
        replay: a.is_replay(),
    }
}
fn youtube_key(id: &str) -> String {
    format!("yt_{}", id.trim_start_matches("youtube:"))
}
fn article_ids(a: &Activity) -> Vec<String> {
    if !a.linked_youtube_ids.is_empty() {
        a.linked_youtube_ids.clone()
    } else if a.summary.contains("youtu") {
        provider::youtube_links(&a.summary)
    } else {
        Vec::new()
    }
}
pub(super) fn sync_members(db: &mut Connection, members: &[Member], stamp: i64) -> Result<()> {
    let old = projects(db)?;
    let posts: Vec<_> = posts(db, stamp)?
        .into_iter()
        .filter(|a| verified_post(a, members))
        .collect();
    let mut linked: BTreeMap<String, Vec<&Activity>> = BTreeMap::new();
    for a in &posts {
        for vid in article_ids(a) {
            linked.entry(vid).or_default().push(a);
        }
    }
    let mut videos:Vec<Activity>=json_rows(db,"SELECT data FROM activities WHERE id LIKE 'youtube:%' AND json_extract(data,'$.kind')='live' ORDER BY published,id")?;
    videos.retain(|a| {
        a.role == "official"
            && !a.date_unknown
            && a.member_ids
                .first()
                .is_some_and(|id| members.iter().any(|m| &m.id == id))
            && Url::parse(&a.url)
                .ok()
                .and_then(|u| provider::youtube_id(&u))
                .is_some_and(|v| a.id == format!("youtube:{v}"))
    });
    let owned: BTreeMap<_, _> = old
        .iter()
        .flat_map(|p| video_ids(p).into_iter().map(move |id| (id, p)))
        .collect();
    let mut consumed = BTreeSet::new();
    let mut output = announcement_goods(&posts, &old, members, stamp);
    let available = |a: &Activity| {
        !excluded_stream(&normalize(&a.title))
            && match a.live_status.as_deref() {
                Some("upcoming") => a.published_at > stamp && a.published_at < stamp + 366 * DAY,
                Some("live") => {
                    a.status_at.unwrap_or(0) > stamp - 1200 && a.published_at <= stamp + 120
                }
                _ => false,
            }
    };
    for a in &videos {
        let id = a.id.trim_start_matches("youtube:");
        if consumed.contains(id) || !available(a) {
            continue;
        }
        let title = normalize(&a.title);
        let linked_posts = linked.get(id).cloned().unwrap_or_default();
        if owned.get(id).is_some_and(|p| !p.id.starts_with("yt_")) {
            continue;
        }
        let from_post = linked_posts.iter().any(|x| {
            special(&normalize(&x.summary)) && x.member_ids.iter().any(|m| a.member_ids.contains(m))
        });
        let collab = a.member_ids.len() >= 3
            || (a.member_ids.len() >= 2 && contains(&title, &["コラボ", "collab", "联动"]));
        if !collab && !special(&title) && !from_post {
            continue;
        }
        let mut group = vec![a];
        // An active session can have an already archived viewpoint when we first
        // discover it. An archive alone must never start a new active project.
        for other in videos.iter().filter(|b| {
            same_stage(a, b)
                && (available(b)
                    || (a.live_status.as_deref() == Some("live")
                        && b.is_replay()
                        && !excluded_stream(&normalize(&b.title))))
        }) {
            let vid = other.id.trim_start_matches("youtube:");
            if !consumed.contains(vid) && !owned.get(vid).is_some_and(|p| !p.id.starts_with("yt_"))
            {
                group.push(other);
            }
        }
        let prior = group
            .iter()
            .find_map(|v| owned.get(v.id.trim_start_matches("youtube:")).copied());
        let group_show = group.len() > 1;
        let mut p = new_item(
            &a.title,
            &a.url,
            &format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg"),
        );
        p.id = prior
            .map(|p| p.id.clone())
            .unwrap_or_else(|| youtube_key(id));
        p.category = if group_show {
            "多视角联动"
        } else if title.contains("誕生日") || title.contains("birthday") {
            "生日特别节目"
        } else if collab {
            "成员联动"
        } else {
            "纪念节目"
        }
        .into();
        p.section = if group_show
            || members.iter().any(|m| m.group == "官方" && a.member_ids.first() == Some(&m.id))
            || collab
                && !contains(
                    &title,
                    &["生誕", "誕生日", "周年", "birthday", "anniversary"],
                ) {
            "group"
        } else {
            "solo"
        }
        .into();
        p.organizer = a.publisher.clone();
        if group_show {
            let tag = tags(&a.title)
                .intersection(&tags(&group[1].title))
                .next()
                .cloned()
                .unwrap_or_default();
            let original = a
                .title
                .replace('＃', "#")
                .split('#')
                .skip(1)
                .find(|s| normalize(s).starts_with(&tag))
                .map(|s| s.chars().take(tag.chars().count()).collect())
                .unwrap_or(tag);
            p.title = format!("#{original} · {} 人联动", a.member_ids.len());
        }
        let mut show = session(
            "show",
            &p.title,
            at(group
                .iter()
                .map(|v| v.published_at)
                .min()
                .unwrap_or(a.published_at)),
            a.member_ids.clone(),
            "",
        );
        for v in group {
            let key = v.id.trim_start_matches("youtube:");
            consumed.insert(key.to_string());
            show.streams.push(link(v));
            if let Some(rows) = linked.get(key) {
                p.sources.extend(rows.iter().map(|post| post.url.clone()));
            }
            if v.live_status.as_deref() == Some("live") {
                p.live_until = p.live_until.max(v.status_at.unwrap_or(0) + 1200);
            }
        }
        // Keep original viewpoints when some of the participating members finish early.
        if let Some(prev) = prior.and_then(|p| p.sessions.first()) {
            for st in &prev.streams {
                if !show.streams.iter().any(|s| s.url == st.url) {
                    if let Some(ended) = videos
                        .iter()
                        .find(|v| v.url == st.url && v.live_status.as_deref() == Some("ended"))
                    {
                        show.streams.push(link(ended));
                    }
                }
            }
        }
        p.sources.extend(show.streams.iter().map(|s| s.url.clone()));
        p.sources.sort();
        p.sources.dedup();
        p.sessions.push(show);
        output.push(p);
    }
    // Use the member's own dated announcement when there is no matching stream yet.
    // No time inference for ambiguous foreign time zones or announcements listing several shows.
    let mut seen = BTreeSet::new();
    for post in &posts {
        let text = normalize(&post.summary);
        if !special(&text)
            || !contains(
                &text,
                &["開催", "配信", "お披露目", "生誕祭", "ライブ", "jst"],
            )
            || contains(
                &text,
                &[
                    "販売",
                    "グッズ",
                    "チケット",
                    "終了",
                    "ありがとう",
                    "振り返り",
                    "練習",
                    "延期",
                    "中止",
                    " pst",
                    " est",
                    " wib",
                    " utc",
                    " pdt",
                    " edt",
                ],
            )
        {
            continue;
        }
        let ids = article_ids(post);
        if ids.len() > 1 {
            continue;
        }
        let host = &post.member_ids[0];
        if !text.contains("jst")
            && !members
                .iter()
                .any(|m| &m.id == host && matches!(m.group.as_str(), "JP" | "DEV_IS"))
        {
            continue;
        }
        let times = dates(&text, post.published_at, false);
        if times.len() != 1 || !active(&times[0], stamp) {
            continue;
        }
        let when = times[0].clone();
        if let Some(id) = ids.first() {
            if consumed.contains(id)
                || owned.get(id).is_some_and(|p| !p.id.starts_with("yt_"))
                || videos.iter().any(|v| v.id == format!("youtube:{id}"))
            {
                continue;
            }
        }
        let key = ids
            .first()
            .map(|s| youtube_key(s))
            .unwrap_or_else(|| format!("x_{}_{}_{}", host, when.day, when.time.replace(':', "")));
        if !seen.insert(key.clone()) {
            continue;
        }
        let cast = names(&post.summary, members);
        let mut p = new_item(
            &post.title,
            &post.url,
            post.thumbnail.as_deref().unwrap_or(""),
        );
        p.id = key;
        p.category = "成员预告".into();
        p.organizer = post.publisher.clone();
        p.section = if members.iter().any(|m| m.group == "官方" && &m.id == host)
            || contains(&text, &["大型", "全体", "対抗戦", "大会", "歌謡祭", "特番"])
        {
            "group"
        } else {
            "solo"
        }
        .into();
        let mut show = session("show", &p.title, when, vec![host.clone()], "");
        show.participants
            .extend(cast.into_iter().filter(|id| id != host));
        if let Some(id) = ids.first() {
            let url = format!("https://www.youtube.com/watch?v={id}");
            show.streams.push(Stream {
                title: post.publisher.clone(),
                url: url.clone(),
                member_id: host.clone(),
                replay: false,
            });
            p.sources.push(url);
        }
        p.sessions.push(show);
        output.push(p);
    }
    let tx = db.transaction().map_err(err)?;
    for mut p in old
        .into_iter()
        .filter(|p| p.id.starts_with("yt_") && !output.iter().any(|n| n.id == p.id))
    {
        if p.live_until > 0
            || video_ids(&p).iter().any(|id| consumed.contains(id))
            || video_ids(&p).iter().any(|id| {
                videos
                    .iter()
                    .any(|v| v.id == format!("youtube:{id}") && !available(v))
            })
        {
            p.live_until = 0;
            if p.sessions.iter().any(|s| active(&s.when, stamp)) {
                p.status = "cancelled".into();
            }
            update(&tx, p, stamp)?;
        }
    }
    for mut p in output {
        // A bad upstream thumbnail or incomplete row must not roll back unrelated shows.
        if !allowed_link(&p.cover) {
            p.cover.clear();
        }
        if let Err(e) = validate(&mut p) {
            eprintln!("忽略无效的成员企划 {} · {e}", p.id);
            continue;
        }
        update(&tx, p, stamp)?;
    }
    tx.commit().map_err(err)
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ShopHealth {
    #[serde(default)]
    geek_jack: geekjack::Health,
    #[serde(default)]
    separate_inventory: bool,
    last_success: Option<i64>,
    error: Option<String>,
    listings: usize,
    #[serde(default)]
    checked_detail: i64,
    #[serde(default)]
    retry_after: i64,
}
pub(super) fn shop_health(db: &Connection) -> Result<ShopHealth> {
    let raw: Option<String> = db
        .query_row(
            "SELECT data FROM project_feed_health WHERE key='shop'",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(err)?;
    raw.as_deref()
        .map(decode)
        .transpose()
        .map(Option::unwrap_or_default)
}
const SHOP: &str = "https://shop.hololivepro.com";
const STORE_PAGES:[&str;2]=[
    "https://shop.hololivepro.com/collections/all?filter.p.m.sales.status=%E8%B2%A9%E5%A3%B2%E4%B8%AD&filter.p.m.custom.goods_top_category=%E3%82%B0%E3%83%83%E3%82%BA&sort_by=created-descending",
    "https://shop.hololivepro.com/collections/all?filter.p.m.custom.goods_top_category=%E3%82%B0%E3%83%83%E3%82%BA&filter.p.m.sales.status=%E8%B2%A9%E5%A3%B2%E4%B8%AD&page=2&sort_by=created-descending"
];
fn shop_items(body: &str, members: &[Member]) -> Result<Vec<Project>> {
    let doc = Html::parse_document(body);
    for (name, value) in [
        ("filter.p.m.sales.status", "販売中"),
        ("filter.p.m.custom.goods_top_category", "グッズ"),
    ] {
        let input =
            Selector::parse(&format!("input[name='{name}'][value='{value}'][checked]")).unwrap();
        if doc.select(&input).next().is_none() {
            return Err("官方商店未确认在售筛选，保留上次结果".into());
        }
    }
    let card = Selector::parse("a.Item_inner[href]").unwrap();
    let image = Selector::parse("img.primary-image[src]").unwrap();
    let title = Selector::parse(".Item_body p").unwrap();
    let mut projects = vec![];
    if doc.select(&card).next().is_none() {
        return Err("官方商店商品列表暂不可读".into());
    }
    for node in doc.select(&card) {
        let Some(slug) = node
            .value()
            .attr("href")
            .and_then(|h| h.strip_prefix("/products/"))
        else {
            continue;
        };
        if !key_valid(slug) || !contains(slug, &["_birthday_", "_anniversary_"]) {
            continue;
        }
        let Some(name) = node
            .select(&title)
            .next()
            .map(|v| v.text().collect::<String>())
        else {
            continue;
        };
        if name.trim().is_empty() || contains(&name, &["ホロスターズ", "HOLOSTARS", "販売終了"])
        {
            continue;
        }
        let cast = names(&name, members);
        if cast.is_empty()
            && !contains(
                slug,
                &[
                    "hololive",
                    "flowglow",
                    "regloss",
                    "fuwamoco",
                    "ririkaraden",
                    "holox",
                ],
            )
        {
            continue;
        }
        let cover = node
            .select(&image)
            .next()
            .and_then(|i| i.value().attr("src"))
            .and_then(provider::image_url)
            .unwrap_or_default();
        let mut p = new_item(&name, &format!("{SHOP}/products/{slug}"), &cover);
        p.id = format!("shop_{slug}");
        p.category = if slug.contains("_birthday_") {
            "生日周边"
        } else {
            "周年周边"
        }
        .into();
        p.section = "goods".into();
        p.organizer = "hololive 官方商店".into();
        p.talents = cast;
        projects.push(p);
    }
    Ok(projects)
}
fn sale_end(text: &str, reference: i64) -> Option<When> {
    let normalized = normalize(text);
    let end = dates(&normalized, reference, false)
        .into_iter()
        .rfind(|t| !t.time.is_empty())?;
    if !preferred_range(&normalized) || end.timestamp()? > reference + 180 * DAY {
        return None;
    }
    Some(end)
}
fn preferred_range(text: &str) -> bool {
    contains(
        text,
        &[
            "受付期間",
            "販売期間",
            "予約期間",
            "受注期間",
            "まで",
            "販売終了",
        ],
    ) && contains(text, &["~", "〜", "まで", "終了"])
}
fn shop_notice(post: &Activity, url: &str) -> Option<When> {
    let (left, _) = post.summary.split_once(url)?;
    if left.contains("/products/") {
        return None;
    }
    let part = left
        .chars()
        .rev()
        .take(150)
        .collect::<String>()
        .chars()
        .rev()
        .collect::<String>();
    if !contains(&normalize(&part), &["グッズ", "販売", "受付期間", "予約"]) {
        return None;
    }
    sale_end(&part, post.published_at)
}
fn product_end(body: &str, stamp: i64) -> Option<When> {
    let doc = Html::parse_document(body);
    let sel = Selector::parse("main").unwrap();
    let text = doc
        .select(&sel)
        .next()?
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let start = ["受付期間", "販売期間", "予約期間", "受注期間"]
        .iter()
        .filter_map(|s| text.find(s))
        .min()?;
    let part = text[start..].chars().take(95).collect::<String>();
    sale_end(&part, stamp)
}
// Use the system HTTP client on macOS for public storefront HTML. Both stores
// serve compressed pages. No shell, user config, cookies, redirects or retries.
#[cfg(target_os = "macos")]
async fn fetch_store(_: &reqwest::Client, url: &str) -> Result<String> {
    use std::{
        io::Read,
        process::{Command, Stdio},
    };
    if !(url.starts_with("https://shop.hololivepro.com/")
        || url.starts_with("https://shop.geekjack.net/")
        || url == "https://shop.geekjack.net")
    {
        return Err("不支持的商店地址".into());
    }
    let url = url.to_owned();
    tokio::task::spawn_blocking(move || {
        const MAX: u64 = 2_000_000;
        let mut job = Command::new("/usr/bin/curl")
            .args([
                "--disable",
                "--silent",
                "--globoff",
                "--proto",
                "=https",
                "--compressed",
                "--max-time",
                "15",
                "--user-agent",
                concat!(
                    "HoloBox/",
                    env!("CARGO_PKG_VERSION"),
                    " (personal desktop RSS reader)"
                ),
                "--write-out",
                "\n%{http_code}",
                "--url",
                &url,
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(err)?;
        let mut bytes = Vec::new();
        let result = job
            .stdout
            .take()
            .unwrap()
            .take(MAX + 5)
            .read_to_end(&mut bytes);
        let status = job.wait().map_err(err)?;
        if result.map_err(err)? > MAX as usize + 4 {
            return Err("商店页面内容过大".into());
        }
        if !status.success() {
            return Err("商店连接失败".into());
        }
        let response = String::from_utf8(bytes).map_err(err)?;
        match response.rsplit_once('\n') {
            Some((body, "200")) => Ok(body.to_owned()),
            Some((_, code)) => Err(format!("商店 HTTP {code}")),
            None => Err("商店响应异常".into()),
        }
    })
    .await
    .map_err(err)?
}
#[cfg(not(target_os = "macos"))]
async fn fetch_store(client: &reqwest::Client, url: &str) -> Result<String> {
    fetch(client, url).await
}
async fn sync_store(
    app: &App,
    client: &reqwest::Client,
    stamp: i64,
    health: &mut ShopHealth,
) -> Result<()> {
    let mut listings = BTreeMap::new();
    let mut complete = true;
    for url in STORE_PAGES {
        if !listings.is_empty() {
            tokio::time::sleep(Duration::from_secs(5)).await;
        }
        match fetch_store(client, url)
            .await
            .and_then(|body| shop_items(&body, &app.members))
        {
            Ok(items) => {
                for p in items {
                    listings.insert(p.id.clone(), p);
                }
            }
            Err(e) => {
                if listings.is_empty() {
                    return Err(e);
                }
                complete = false;
                break;
            }
        }
    }
    if listings.is_empty() {
        return Err("未取得有效的纪念周边列表".into());
    }
    save_listings(app, Some(client), stamp, health, listings, complete).await
}
// Keep each shop's deadline stable across refreshes. Legacy rows used "sale"
// for either store, so preserve that ID to avoid resending a delivered alert.
fn sale_deadline(p: &Project, geek: bool) -> Option<&Deadline> {
    p.deadlines
        .iter()
        .find(|d| d.kind == Kind::Sale && geekjack::product_link(&d.url) == geek)
}

fn set_sale(p: &mut Project, mut when: When, url: &str) {
    let geek = geekjack::product_link(url);
    let previous = sale_deadline(p, geek);
    if let Some(prev) = previous.filter(|d| d.when.day == when.day && when.time.is_empty()) {
        when.clone_from(&prev.when);
    }
    let mut node = cutoff(Kind::Sale, when, url);
    if let Some(prev) = previous {
        node.id.clone_from(&prev.id);
    } else if geek {
        node.id = "sale_geekjack".into();
    } else if p.deadlines.iter().any(|d| d.id == "sale") {
        node.id = "sale_official".into();
    }
    node.title = if geek {
        "Geek Jack 预售截止"
    } else {
        "官方商店预售截止"
    }
    .into();
    p.deadlines
        .retain(|d| d.kind != Kind::Sale || geekjack::product_link(&d.url) != geek);
    p.deadlines.push(node);
    p.deadlines.sort_by_key(|d| geekjack::product_link(&d.url));
}

// Only the official feed can have an in-stock listing without a known deadline.
// Its short-lived availability must never become a calendar or reminder time.
fn store_until(p: &Project, geek: bool) -> i64 {
    if let Some(node) = sale_deadline(p, geek) {
        return geekjack::expires(&node.when).unwrap_or_default();
    }
    if geek {
        return 0;
    }
    p.official_listed_until
}

fn refresh_sale_status(p: &mut Project, stamp: i64) {
    if sale_deadline(p, false).is_some() {
        p.official_listed_until = 0;
    }
    p.listed_until = store_until(p, false).max(store_until(p, true));
    p.status = if p.listed_until > stamp {
        "scheduled"
    } else {
        "cancelled"
    }
    .into();
}

async fn save_listings(
    app: &App,
    client: Option<&reqwest::Client>,
    stamp: i64,
    health: &mut ShopHealth,
    mut listings: BTreeMap<String, Project>,
    complete: bool,
) -> Result<()> {
    let notices = posts(&*app.db()?, stamp)?
        .into_iter()
        .filter(|a| a.summary.contains(SHOP) && verified_post(a, &app.members))
        .collect::<Vec<_>>();
    let old = projects(&*app.db()?)?;
    for p in listings.values_mut() {
        p.official_listed_until = stamp + 36 * 3600;
        if let Some(prev) = old.iter().find(|prev| prev.id == p.id) {
            p.deadlines = prev.deadlines.clone();
            p.sources = prev.sources.clone();
            if !p.sources.contains(&p.official_url) {
                p.sources.insert(0, p.official_url.clone());
            }
        }
        for post in &notices {
            if !post.member_ids.iter().any(|id| p.talents.contains(id)) {
                continue;
            }
            if let Some(end) = shop_notice(post, &p.official_url) {
                if !p.sources.contains(&post.url) {
                    p.sources.push(post.url.clone());
                }
                set_sale(p, end, &p.official_url.clone());
                break;
            }
        }
    }
    // A failed product page must never invalidate a successful in-stock listing.
    if let Some(client) =
        client.filter(|_| complete && stamp - health.checked_detail >= POLL as i64)
    {
        let unknown = listings
            .values_mut()
            .filter(|p| sale_deadline(p, false).is_none_or(|d| d.when.time.is_empty()))
            .collect::<Vec<_>>();
        let len = unknown.len();
        if len > 0 {
            let p = unknown
                .into_iter()
                .nth((stamp / POLL as i64) as usize % len)
                .unwrap();
            health.checked_detail = stamp;
            tokio::time::sleep(Duration::from_secs(5)).await;
            if let Ok(body) = fetch_store(client, &p.official_url).await {
                if let Some(end) = product_end(&body, stamp) {
                    set_sale(p, end, &p.official_url.clone());
                }
            }
        }
    }
    let mut db = app.db()?;
    let tx = db.transaction().map_err(err)?;
    for p in listings.values_mut() {
        // A member announcement may have arrived during the HTTP request.
        // Carry forward its official date instead of rolling it back.
        if let Some(latest) = get_project(&tx, &p.id)? {
            if old
                .iter()
                .find(|v| v.id == p.id)
                .is_none_or(|v| v.revision != latest.revision)
            {
                for source in &latest.sources {
                    if !p.sources.contains(source) {
                        p.sources.push(source.clone());
                    }
                }
                if let Some(d) = sale_deadline(&latest, false) {
                    set_sale(p, d.when.clone(), &d.url);
                }
            }
        }
        refresh_sale_status(p, stamp);
        update(&tx, p.clone(), stamp)?;
    }
    if complete {
        // A complete new listing supersedes the previous one. Partial downloads never delist anything.
        for mut item in projects(&tx)?.into_iter().filter(|p| {
            p.section == "goods"
                && p.id.starts_with("shop_")
                && !listings.contains_key(&p.id)
                && p.official_url.starts_with(SHOP)
                && sale_deadline(p, false).is_none()
                && p.status == "scheduled"
        }) {
            item.official_listed_until = 0;
            refresh_sale_status(&mut item, stamp);
            update(&tx, item, stamp)?;
        }
    }
    tx.commit().map_err(err)?;
    health.listings = listings.len();
    if !complete {
        health.last_success = Some(stamp);
        health.error = Some("商店部分更新，其余沿用缓存".into());
        health.retry_after = stamp + POLL as i64;
    }
    Ok(())
}
// Keep the regular 30-minute schedule. A manual refresh may retry a failed
// store after five minutes, without polling the healthy store a second time.
fn store_due(next: i64, needs_retry: bool, stamp: i64) -> bool {
    next <= stamp || (needs_retry && next - stamp <= POLL as i64 - 300)
}
pub(super) async fn sync_shop(app: &App, client: &reqwest::Client, stamp: i64) -> Result<()> {
    let mut state = shop_health(&*app.db()?)?;
    // Legacy rows do not say how long an undated official listing is valid
    // independently of Geek Jack. Keep the last count until a complete scan.
    if store_due(
        state.retry_after,
        state.error.is_some() || !state.separate_inventory,
        stamp,
    ) {
        state.error = None;
        state.retry_after = 0;
        match sync_store(app, client, stamp, &mut state).await {
            Ok(()) => {
                state.separate_inventory |= state.error.is_none();
                state.last_success = Some(now());
                state.retry_after = stamp + POLL as i64;
            }
            Err(reason) => {
                state.retry_after = stamp + POLL as i64;
                state.error = Some(
                    if reason.contains("429") {
                        "官方商店请求受限，稍后自动重试"
                    } else {
                        "官方商店暂不可用，保留已同步的周边"
                    }
                    .into(),
                );
            }
        }
    }
    geekjack::sync(app, client, stamp, &mut state.geek_jack).await;
    let items = projects(&*app.db()?)?;
    let active = items
        .iter()
        .filter(|p| p.section == "goods" && p.status == "scheduled" && p.listed_until > stamp)
        .collect::<Vec<_>>();
    if state.separate_inventory {
        state.listings = active
            .iter()
            .filter(|p| store_until(p, false) > stamp)
            .count();
    }
    geekjack::count(&mut state.geek_jack, &active, stamp);
    app.db()?
        .execute(
            "INSERT OR REPLACE INTO project_feed_health VALUES('shop',?1)",
            [encode(&state)?],
        )
        .map_err(err)?;
    Ok(())
}

// This cache belongs to projects only. It must not subscribe the user or fill the regular inbox.
async fn check_handle(app: &App, client: &reqwest::Client) -> Result<()> {
    let now = now();
    let (member, account, settings) = {
        let db = app.db()?;
        let settings = crate::store::settings(&db)?;
        if settings.x_feed != crate::model::DEFAULT_X_FEED {
            return Ok(());
        }
        let subscribed = crate::store::sources(&db)?
            .into_iter()
            .filter(|s| s.kind == "x")
            .map(|s| s.account.to_ascii_lowercase())
            .collect::<BTreeSet<_>>();
        let mut next = db
            .prepare("SELECT next_poll FROM project_handles WHERE account=?1")
            .map_err(err)?;
        let mut candidates = vec![];
        for m in &app.members {
            let Some(account) = &m.x else { continue };
            if subscribed.contains(&account.to_lowercase()) {
                continue;
            }
            let poll: i64 = next
                .query_row([account], |r| r.get(0))
                .optional()
                .map_err(err)?
                .unwrap_or(0);
            if poll <= now {
                candidates.push((poll, m, account));
            }
        }
        let Some((_, m, name)) = candidates.into_iter().min_by_key(|(stamp, _, _)| *stamp) else {
            return Ok(());
        };
        (m, name, settings)
    };
    let source = Source::new(
        "x",
        Some(member.id.clone()),
        &member.name,
        account,
        "official",
    );
    let result = crate::pull(client, &source, &settings, app).await;
    let mut db = app.db()?;
    let tx = db.transaction().map_err(err)?;
    if let Ok(feed) = result {
        for post in feed.activities {
            if post.published_at > now - 45 * DAY
                && verified_post(&post, &app.members)
                && (post.summary.contains(SHOP)
                    || special(&normalize(&post.summary))
                    || !article_ids(&post).is_empty())
            {
                tx.execute(
                    "INSERT OR REPLACE INTO project_posts VALUES(?1,?2,?3)",
                    params![post.id, post.published_at, encode(&post)?],
                )
                .map_err(err)?;
            }
        }
        tx.execute(
            "INSERT OR REPLACE INTO project_handles VALUES(?1,?2,?3,0)",
            params![account, now + 3600, now],
        )
        .map_err(err)?;
    } else {
        tx.execute("INSERT INTO project_handles VALUES(?1,?2+3600,NULL,1) ON CONFLICT(account) DO UPDATE SET failures=failures+1, next_poll=?2+min(21600,3600*(failures+1))",params![account,now]).map_err(err)?;
    }
    tx.execute(
        "DELETE FROM project_posts WHERE published<?1",
        [now - 45 * DAY],
    )
    .map_err(err)?;
    tx.commit().map_err(err)
}
pub async fn supplemental_loop(app: &App, client: &reqwest::Client) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Shop).await;
        if let Err(e) = check_handle(app, client).await {
            eprintln!("企划公告同步暂不可用 · {e}");
        }
        tokio::time::sleep(Duration::from_secs(30)).await;
    }
}
static PRODUCT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https://shop\.hololivepro\.com/(?:en/)?products/([a-zA-Z0-9_-]+)").unwrap()
});
fn announcement_goods(
    posts: &[Activity],
    old: &[Project],
    members: &[Member],
    stamp: i64,
) -> Vec<Project> {
    let mut seen = BTreeSet::new();
    let mut output = vec![];
    for post in posts {
        let Some(m) = members.iter().find(|m| post.member_ids.contains(&m.id)) else {
            continue;
        };
        let Some(product) = PRODUCT.captures(&post.summary) else {
            continue;
        };
        let slug = &product[1];
        if !contains(slug, &["_birthday_", "_anniversary_"]) || !key_valid(slug) {
            continue;
        }
        let normalized = |s: &str| {
            s.to_ascii_lowercase()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .collect::<String>()
        };
        if !normalized(slug).starts_with(&normalized(&m.id))
            && !normalized(slug).starts_with(&normalized(&m.roman))
        {
            continue;
        }
        let Some(end) = shop_notice(post, &product[0]) else {
            continue;
        };
        if !seen.insert(slug.to_owned()) {
            continue;
        }
        let Some(deadline) = end.timestamp() else {
            continue;
        };
        let id = format!("shop_{slug}");
        let url = format!("{SHOP}/products/{slug}");
        let mut p = match old.iter().find(|p| p.id == id) {
            Some(p)
                if (p.status != "scheduled" && deadline <= stamp)
                    || (p.sources.contains(&post.url)
                        && sale_deadline(p, false).is_some_and(|n| n.when == end)) =>
            {
                continue
            }
            Some(p) => p.clone(),
            None if deadline <= stamp => continue,
            None => {
                let label = if slug.contains("_birthday_") {
                    "生日周边"
                } else {
                    "周年周边"
                };
                let mut p = new_item(
                    &format!("{} · {label}", m.name),
                    &url,
                    post.thumbnail.as_deref().unwrap_or(""),
                );
                p.id = id;
                p.category = label.into();
                p.section = "goods".into();
                p.organizer = "hololive 官方商店".into();
                p.talents = vec![m.id.clone()];
                p
            }
        };
        if geekjack::product_link(&p.official_url) {
            p.official_url.clone_from(&url);
            p.organizer = "hololive 官方商店".into();
            if !p.sources.contains(&url) {
                p.sources.insert(0, url.clone());
            }
        }
        set_sale(&mut p, end, &url);
        refresh_sale_status(&mut p, stamp);
        if !p.sources.contains(&post.url) {
            p.sources.push(post.url.clone());
        }
        output.push(p);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    fn time(day: &str) -> i64 {
        When {
            day: day.into(),
            time: "12:00".into(),
            offset: "+09:00".into(),
        }
        .timestamp()
        .unwrap()
    }
    #[test]
    fn verified_shop_filters_and_sale_dates() {
        let body = r#"<input name="filter.p.m.sales.status" value="販売中" checked><input name="filter.p.m.custom.goods_top_category" value="グッズ" checked>
        <a class="Item_inner" href="/products/ookamimio_anniversary_8th"><h3 class="Item_body"><p>大神ミオ 活動8周年記念</p></h3></a>
        <a class="Item_inner" href="/products/ookamimio_album"><h3 class="Item_body"><p>大神ミオ 3rd ALBUM</p></h3></a>"#;
        let members: Vec<Member> = decode(include_str!("../members.json")).unwrap();
        let items = shop_items(body, &members).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].talents, ["ookami-mio"]);
        assert!(shop_items(&body.replace("checked", ""), &members).is_err());
        let reference = time("2026-12-07");
        let end = sale_end(
            "🌟受付期間🌟 2026年12月7日(月) 21時00分 ～ 2027年1月12日(火) 18時00分",
            reference,
        )
        .unwrap();
        assert_eq!(
            (end.day.as_str(), end.time.as_str()),
            ("2027-01-12", "18:00")
        );
        assert_eq!(
            sale_end("グッズ発売中❣1/4(月)18:00まで", reference)
                .unwrap()
                .day,
            "2027-01-04"
        );
        assert!(sale_end("発送予定 2027年2月5日 12:00", reference).is_none());
    }
    #[test]
    fn official_session_order_does_not_move_a_follow_or_its_reminder() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let stamp = time("2026-12-12");
        let mut article = Article {
            title: "ユニット 1stライブ".into(),
            text: "開催日時 A場 2027年2月20日 開演 13:00 B場 2027年2月20日 開演 18:00".into(),
            url: format!("{SITE}/events/two/"),
            checked_at: stamp,
            cover: String::new(),
            related: vec![],
        };
        let publish = |db: &mut Connection, article: &Article| {
            record_article(db, article).unwrap();
            publish_official(db, &[], article.checked_at).unwrap();
            projects(db).unwrap().pop().unwrap()
        };
        let p = publish(&mut db, &article);
        let a = &p.sessions[0];
        apply(
            &mut db,
            Edit::Follow {
                follow: Follow {
                    project_id: p.id.clone(),
                    session_id: a.id.clone(),
                    kinds: vec![Kind::Start],
                    muted_sale_stores: vec![],
                    desktop: false,
                },
                enabled: true,
            },
        )
        .unwrap();
        article.checked_at += 1;
        article.text = "開催日時 B場 2027年2月20日 開演 18:00 Ａ場 2027年2月20日 開演 13:00".into();
        let moved = publish(&mut db, &article);
        assert_eq!(moved.sessions[0].when, a.when);
        assert_eq!(moved.sessions[1].when, p.sessions[1].when);
        assert!(moved.pending_sources.is_empty());
        let rules = follows(&db).unwrap();
        assert_eq!(rules[0].session_id, a.id);
        let start = a.when.timestamp().unwrap();
        tick(&db, &[moved], &rules, start - 1200).unwrap();
        tick(
            &db,
            &projects(&db).unwrap(),
            &rules,
            p.sessions[1].when.timestamp().unwrap() - 1200,
        )
        .unwrap();
        let alerts = alert_rows(&db).unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].session_id, a.id);
        assert_eq!(alerts[0].deadline, start);

        article.checked_at += 1;
        article.text = article.text.replace("13:00", "14:00");
        let changed = publish(&mut db, &article);
        assert_eq!(changed.sessions[0].id, a.id);
        assert_eq!(changed.sessions[0].when.time, "14:00");
        assert_eq!(changed.sessions[1].when.time, "18:00");
        assert!(changed.pending_sources.is_empty());

        article.checked_at += 1;
        article.text = article.text.replace("B場", "A場").replace("14:00", "15:00");
        let uncertain = publish(&mut db, &article);
        assert_eq!(uncertain.sessions[0].when.time, "14:00");
        assert_eq!(uncertain.sessions[1].when.time, "18:00");
        assert_eq!(uncertain.pending_sources, vec![article.url.clone()]);
        assert!(uncertain
            .agenda()
            .iter()
            .all(|n| n.pending && due(n, n.when.timestamp().unwrap() - 900).is_none()));
    }

    #[test]
    fn legacy_sessions_need_unique_reviewed_labels_and_times() {
        let stamp = time("2026-12-12");
        let article = Article {
            title: "ユニット 1stライブ".into(),
            text: "開催⽇時 DAY1 ： 2027年2月13日（土） 開場 16:30 / 開演 18:00 DAY2 ： 2027年2月14日（日） 開場 16:30 / 開演 18:00 会場 東京".into(),
            url: format!("{SITE}/events/legacy/"),
            checked_at: stamp, cover: String::new(), related:vec![]
        };
        let reviewed = extract_official(&article, &[], stamp).unwrap().sessions;
        let mut old = reviewed.clone();
        old[0].title = "第 1 场".into();
        old[1].title = "第 2 场".into();
        let mut fresh = reviewed.clone();
        fresh.reverse();
        fresh[1].title = "DAY 1".into();
        fresh[1].when.time = "19:30".into();
        let matched = match_shows(&old, &fresh, &reviewed).unwrap();
        assert_eq!(matched[0].when.time, "19:30");
        assert_eq!(matched[1].when.time, "18:00");
        assert!(match_shows(&old, &fresh, &[]).is_none());
        assert!(match_shows(&old, &fresh[..1], &reviewed).is_none());
        assert!(match_shows(&old, &old, &reviewed).is_none());
        let mut simultaneous = reviewed.clone();
        simultaneous[1].when = reviewed[0].when.clone();
        assert!(match_shows(&old, &fresh, &simultaneous).is_none());
        assert!(match_shows(&simultaneous, &fresh, &[]).is_some());
        assert_eq!(
            show_dates(
                "【昼公演】 2027年2月13日 15:00 【夜公演】 2027年2月13日 15:00",
                stamp
            )
            .len(),
            2
        );
    }

    #[test]
    fn official_pages_use_show_dates_not_lotteries_and_skip_old_reports() {
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let stamp = time("2026-12-12");
        let mut a=Article{title:"ユニット 1stライブ".into(),text:"開催⽇時 2027年2月20日（土） 開場 17:00 / 開演 18:30 会場 東京 チケット 先行抽選 2026年12月16日".into(),
          url:format!("{SITE}/events/future/"),checked_at:stamp,cover:String::new(),related:vec![]};
        record_article(&db, &a).unwrap();
        publish_official(&mut db, &[], stamp).unwrap();
        let p = projects(&db).unwrap().pop().unwrap();
        assert_eq!(p.sessions.len(), 1);
        assert_eq!(p.sessions[0].when.time, "18:30");
        a.checked_at += 1;
        a.text = a.text.replace("18:30", "19:00");
        record_article(&db, &a).unwrap();
        publish_official(&mut db, &[], stamp + 1).unwrap();
        let changed = projects(&db).unwrap();
        assert_eq!(changed.len(), 1);
        assert_eq!(changed[0].id, p.id);
        assert_eq!(changed[0].sessions[0].when.time, "19:00");
        a.title.push_str(" 開催中止");
        record_article(&db, &a).unwrap();
        publish_official(&mut db, &[], stamp + 2).unwrap();
        assert_eq!(projects(&db).unwrap()[0].status, "cancelled");
        a.title = "イベントライブ".into();
        a.text = "開催日時 2025年2月1日 10:00".into();
        a.url = format!("{SITE}/events/old/");
        record_article(&db, &a).unwrap();
        publish_official(&mut db, &[], stamp + 3).unwrap();
        assert_eq!(projects(&db).unwrap().len(), 1);
        assert_eq!(review_count(&db).unwrap(), 0);
        a.title = "ライブ速報レポート".into();
        assert!(extract_official(&a, &[], stamp).is_none());
    }
    #[test]
    fn english_events_require_zone_before_generating_reminders() {
        let stamp = time("2026-12-12");
        let mut a = Article {
            title: "Hololive concert".into(),
            text: "Concert date: February 15, 2027 at 6:30 PM JST. Tickets on December 16, 2026"
                .into(),
            url: format!("{SITE}/en/news/concert/"),
            checked_at: stamp,
            cover: String::new(),
            related: vec![],
        };
        let p = extract_official(&a, &[], stamp).unwrap();
        assert_eq!(p.sessions.len(), 1);
        assert_eq!(p.sessions[0].when.day, "2027-02-15");
        assert_eq!(p.sessions[0].when.time, "18:30");
        a.text = "Concert date: February 15, 2027 18:30 PST".into();
        assert!(extract_official(&a, &[], stamp).unwrap().sessions[0]
            .when
            .time
            .is_empty());
    }

    pub(super) fn post_example() -> Activity {
        serde_json::from_value(serde_json::json!({
          "id":"x:456","url":"https://x.com/ookamimio/status/456","platform":"x","kind":"post","role":"official","memberIds":["ookami-mio"],
          "publishedAt":time("2026-12-07"),"receivedAt":time("2026-12-07"),"publisher":"大神ミオ","title":"活動8周年記念",
          "summary":"グッズ受付期間 2026年12月7日(月) 21時00分 ～ 2027年1月12日(火) 18時00分 https://shop.hololivepro.com/products/ookamimio_anniversary_8th"
        })).unwrap()
    }
    #[test]
    fn direct_shop_post_survives_outage_matches_author_and_expires() {
        let members: Vec<Member> = decode(include_str!("../members.json")).unwrap();
        let stamp = time("2026-12-12");
        let mut post = post_example();
        assert!(verified_post(&post, &members));
        let items = announcement_goods(&[post.clone()], &[], &members, stamp);
        assert_eq!(items.len(), 1);
        let n = items[0].agenda().pop().unwrap();
        assert_eq!(n.kind, Kind::Sale);
        assert!(due(&n, items[0].listed_until - 86400).is_some());
        assert!(due(&n, items[0].listed_until).is_none());
        assert!(announcement_goods(&[post.clone()], &items, &members, stamp).is_empty());
        assert!(announcement_goods(&[post.clone()], &[], &members, time("2027-01-13")).is_empty());
        post.url = "https://x.com/unrelated/status/456".into();
        assert!(!verified_post(&post, &members));
    }
    #[test]
    fn simultaneous_streams_require_same_roster_and_distinctive_tag() {
        let mut a = post_example();
        a.member_ids = vec!["a".into(), "b".into(), "c".into()];
        a.title = "#ホロ7DTD #hololive".into();
        let mut b = a.clone();
        b.member_ids.swap(0, 1);
        assert!(same_stage(&a, &b));
        b.published_at += DAY;
        assert!(!same_stage(&a, &b));
        b.published_at -= DAY;
        b.title = "#hololive".into();
        assert!(!same_stage(&a, &b));
        b.title = a.title.clone();
        b.member_ids.pop();
        assert!(!same_stage(&a, &b));
        assert!(excluded_stream("切り抜き #ホロ7dtd"));
    }
    #[test]
    fn ongoing_group_keeps_archived_viewpoints_without_reopening_old_sessions() {
        let members: Vec<Member> = decode(include_str!("../members.json")).unwrap();
        let mut db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        db.execute_batch(
            "CREATE TABLE activities(id TEXT PRIMARY KEY,published INTEGER,data TEXT)",
        )
        .unwrap();
        let now = time("2026-12-12");
        for (i, id) in ["AAAAA000001", "BBBBB000002", "CCCCC000003"]
            .iter()
            .enumerate()
        {
            let mut a = post_example();
            a.id = format!("youtube:{id}");
            a.kind = "live".into();
            a.platform = "youtube".into();
            a.title = "#ホロ7DTD".into();
            a.url = format!("https://www.youtube.com/watch?v={id}");
            a.member_ids = vec!["ookami-mio".into(), "azki".into(), "nekomata-okayu".into()];
            a.member_ids.swap(0, i);
            a.status_at = Some(now);
            a.published_at = now - 3600;
            a.live_status = Some(if i == 0 { "live" } else { "ended" }.into());
            a.youtube_replay_verified = i != 0;
            if i == 2 {
                a.published_at -= DAY;
            }
            db.execute(
                "INSERT INTO activities VALUES(?1,?2,?3)",
                params![a.id, a.published_at, encode(&a).unwrap()],
            )
            .unwrap();
        }
        sync_members(&mut db, &members, now).unwrap();
        let rows = projects(&db).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sessions[0].streams.len(), 2);
        assert!(rows[0].sessions[0].streams[1].replay);
        assert!(rows[0].live_until > now);
        sync_members(&mut db, &members, now + 1300).unwrap();
        assert_eq!(projects(&db).unwrap()[0].live_until, 0);
    }
    #[test]
    #[ignore = "run only with isolated data directory and public sources"]
    fn isolated_preview() {
        let folder = std::path::PathBuf::from(std::env::var("HOLOBOX_QA").unwrap());
        assert!(folder.starts_with("/tmp") && folder.join("qa-only").exists());
        let app = App::open(folder.clone(), None).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let client = crate::http_client().unwrap();
                if folder.join("physical").exists() {
                    let mut listings = BTreeMap::new();
                    let mut stamp = now();
                    for file in ["physical", "physical2"] {
                        let path = folder.join(file);
                        stamp = stamp.min(
                            std::fs::metadata(&path)
                                .unwrap()
                                .modified()
                                .unwrap()
                                .duration_since(std::time::UNIX_EPOCH)
                                .unwrap()
                                .as_secs() as i64,
                        );
                        for p in shop_items(&std::fs::read_to_string(path).unwrap(), &app.members)
                            .unwrap()
                        {
                            listings.insert(p.id.clone(), p);
                        }
                    }
                    let mut health = ShopHealth {
                        last_success: Some(stamp),
                        ..Default::default()
                    };
                    save_listings(&app, None, stamp, &mut health, listings, true)
                        .await
                        .unwrap();
                    app.db()
                        .unwrap()
                        .execute(
                            "INSERT OR REPLACE INTO project_feed_health VALUES('shop',?1)",
                            [encode(&health).unwrap()],
                        )
                        .unwrap();
                }
                check_handle(&app, &client).await.unwrap();
                poll(&app, &client).await.unwrap()
            });
        let db = app.db().unwrap();
        let view = data(&db).unwrap();
        println!("official={:?} shop={:?}", view.health, view.shop);
        for p in &view.projects {
            println!(
                "{} {} {} {} viewpoints · {} deadlines · {} sources",
                p.section,
                p.category,
                p.title.chars().take(25).collect::<String>(),
                p.sessions.iter().map(|s| s.streams.len()).sum::<usize>(),
                p.deadlines.len(),
                p.sources.len()
            );
        }
        std::fs::write(folder.join("view.json"), encode(&view).unwrap()).unwrap();
    }
}
