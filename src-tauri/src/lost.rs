// Quarantine is reversible. Keep the underlying activity and all foreign IDs intact.
use crate::{
    extras,
    model::{now, Activity},
    store, App,
};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::time::Duration;
type Result<T> = std::result::Result<T, String>;
fn err(e: impl ToString) -> String {
    e.to_string()
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lost {
    activity: Activity,
    reason: String,
    confirmed_at: i64,
}
pub fn schema(db: &Connection) -> rusqlite::Result<()> {
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS media_availability(
        id TEXT PRIMARY KEY REFERENCES activities(id) ON DELETE CASCADE,
        reason TEXT,confirmed_at INTEGER,next_check INTEGER NOT NULL);",
    )
}
pub fn list(db: &Connection) -> Result<Vec<Lost>> {
    let mut q = db
        .prepare(
            "SELECT a.data,m.reason,m.confirmed_at FROM media_availability m
        JOIN activities a ON a.id=m.id WHERE reason IS NOT NULL ORDER BY a.published DESC",
        )
        .map_err(err)?;
    let rows = q
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?, r.get(2)?)))
        .map_err(err)?;
    rows.map(|r| {
        let (raw, reason, confirmed_at) = r.map_err(err)?;
        Ok(Lost {
            activity: serde_json::from_str(&raw).map_err(err)?,
            reason,
            confirmed_at,
        })
    })
    .collect()
}
fn candidates(db: &Connection, stamp: i64) -> Result<Vec<String>> {
    let mut q = db
        .prepare(
            "SELECT a.id FROM activities a LEFT JOIN media_availability m ON m.id=a.id
        WHERE a.id LIKE 'youtube:%' AND coalesce(m.next_check,0)<=?1 AND
        (m.reason IS NOT NULL OR (a.published < ?1-270 AND json_extract(a.data,'$.kind')='live'
        AND json_extract(a.data,'$.liveStatus') IN ('upcoming','live')
        AND coalesce(json_extract(a.data,'$.statusAt'),0) < ?1-270))
        ORDER BY coalesce(m.next_check,0),a.published DESC LIMIT 4",
        )
        .map_err(err)?;
    let rows = q.query_map([stamp], |r| r.get(0)).map_err(err)?;
    rows.collect::<rusqlite::Result<_>>().map_err(err)
}
fn reason(body: &[u8], id: &str) -> Option<&'static str> {
    let data = extras::youtube_page_json(
        std::str::from_utf8(body).ok()?,
        "var ytInitialPlayerResponse = ",
    )?;
    if data
        .pointer("/videoDetails/videoId")
        .and_then(|v| v.as_str())
        .is_some_and(|s| s != id)
    {
        return None;
    }
    let p = &data["playabilityStatus"];
    let status = p["status"].as_str()?;
    let title = p["reason"].as_str().unwrap_or("");
    let detail=p.pointer("/errorScreen/playerInterstitialRenderer/content/interstitialViewModel/description/content")
        .or_else(||p.pointer("/errorScreen/playerErrorMessageRenderer/subreason/simpleText"))
        .and_then(|v|v.as_str()).unwrap_or("");
    match (status, title) {
        ("LOGIN_REQUIRED" | "ERROR", "Private video" | "This video is private.") => Some("private"),
        ("ERROR", _)
            if [detail, title].iter().any(|s| {
                s.trim_end_matches('.') == "This video has been removed by the uploader"
            }) =>
        {
            Some("removed")
        }
        _ => None,
    }
}
fn record(db: &mut Connection, key: &str, body: &[u8], stamp: i64) -> Result<bool> {
    let id = key.strip_prefix("youtube:").ok_or("非 YouTube 条目")?;
    let Some(a) = store::load_activity(db, key)? else {
        return Ok(false);
    };
    let unavailable = reason(body, id);
    if unavailable.is_none() {
        if let Some(kind) = extras::youtube_watch_type(body, id, stamp) {
            // A normal page is authoritative again. Reuse the existing classifier.
            return store::record_youtube_watch_checks(db, &[(key.to_owned(), Some(kind))], stamp);
        }
    }
    if let Some(unavailable) = unavailable.filter(|_| {
        a.kind == "live"
            && a.published_at < stamp - 270
            && matches!(a.live_status.as_deref(), Some("upcoming" | "live"))
            && a.status_at.unwrap_or(0) < stamp - 270
    }) {
        db.execute(
            "INSERT OR REPLACE INTO media_availability VALUES(?1,?2,?3,?4)",
            params![key, unavailable, stamp, stamp + 86400],
        )
        .map_err(err)?;
        return Ok(true);
    }
    db.execute(
        "INSERT INTO media_availability(id,next_check) VALUES(?1,?2)
        ON CONFLICT(id) DO UPDATE SET next_check=excluded.next_check",
        params![key, stamp + 3600],
    )
    .map_err(err)?;
    Ok(false)
}
pub(crate) async fn check(app: &App, client: &reqwest::Client) -> Result<bool> {
    let mut changed = false;
    let items = candidates(&*app.db()?, now())?;
    for key in items {
        let Some(id) = key
            .strip_prefix("youtube:")
            .filter(|s| extras::valid_youtube_id(s))
        else {
            continue;
        };
        let body = crate::download_body(crate::youtube_watch(client, id))
            .await
            .unwrap_or_default();
        changed |= record(&mut *app.db()?, &key, &body, now())?;
    }
    Ok(changed)
}
pub async fn run(app: &App, client: &reqwest::Client, on_change: &(impl Fn() + Sync)) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Video).await;
        match check(app, client).await {
            Ok(true) => on_change(),
            Err(e) => eprintln!("失传媒体复查失败 · {e}"),
            _ => (),
        }
        tokio::time::sleep(Duration::from_secs(60)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;
    const PRIVATE:&[u8]=br#"var ytInitialPlayerResponse = {"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Private video"}};"#;
    const REMOVED:&[u8]=br#"var ytInitialPlayerResponse = {"playabilityStatus":{"status":"ERROR","reason":"Video unavailable","errorScreen":{"playerErrorMessageRenderer":{"subreason":{"simpleText":"This video has been removed by the uploader."}}}}};"#;
    const ID: &str = "youtube:123456789_A";
    fn fixture(t: i64) -> Connection {
        let members: Vec<crate::model::Member> =
            serde_json::from_str(include_str!("members.json")).unwrap();
        let db = store::open(Path::new(":memory:"), &members).unwrap();
        let row = json!({"id":ID,"kind":"live","platform":"youtube","liveStatus":"upcoming","memberIds":["shirakami-fubuki"],"title":"test","publisher":"test","role":"creator","url":"https://www.youtube.com/watch?v=123456789_A","summary":"","publishedAt":t,"statusAt":t,"receivedAt":t});
        db.execute(
            "INSERT INTO activities VALUES(?1,?2,?2,?3)",
            params![ID, t, row.to_string()],
        )
        .unwrap();
        db.execute(
            "INSERT INTO bookmarks VALUES(?1,?2)",
            params![ID, row.to_string()],
        )
        .unwrap();
        db
    }
    #[test]
    fn only_definitive_evidence_archives_stale_streams() {
        let t = now();
        assert_eq!(reason(REMOVED, "123456789_A"), Some("removed"));
        let mut db = fixture(t);
        assert!(candidates(&db, t + 120).unwrap().is_empty());
        assert!(!record(&mut db, ID, PRIVATE, t + 10).unwrap());
        assert_eq!(candidates(&db, t + 4000).unwrap(), [ID]);
        for body in [b"".as_slice(),br#"var ytInitialPlayerResponse = {"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Sign in to confirm your age"}};"#,br#"var ytInitialPlayerResponse = {"videoDetails":{"videoId":"abcdefghijk"},"playabilityStatus":{"status":"LOGIN_REQUIRED","reason":"Private video"}};"#]{
            assert!(!record(&mut db,ID,body,t+4000).unwrap());
            assert!(list(&db).unwrap().is_empty());
            assert_eq!(store::timeline(&db).unwrap().len(),1);
        }
    }
    #[test]
    fn restored_video_returns_without_losing_bookmark() {
        let t = now();
        let mut db = fixture(t - 7200);
        assert!(record(&mut db, ID, PRIVATE, t).unwrap());
        assert!(store::timeline(&db).unwrap().is_empty());
        assert_eq!(store::bookmarks(&db).unwrap().len(), 1);
        assert!(candidates(&db, t + 86399).unwrap().is_empty());
        assert_eq!(candidates(&db, t + 86400).unwrap(), [ID]);
        assert!(!record(&mut db, ID, b"", t + 86400).unwrap());
        assert_eq!(list(&db).unwrap()[0].confirmed_at, t);
        let page=br#"var ytInitialPlayerResponse = {"playabilityStatus":{"status":"OK"},"videoDetails":{"isLiveContent":true,"videoId":"123456789_A"},"microformat":{"playerMicroformatRenderer":{"liveBroadcastDetails":{"startTimestamp":"2025-12-01T12:00:00Z","endTimestamp":"2025-12-01T13:30:00Z"}}}};"#;
        assert!(record(&mut db, ID, page, t + 90000).unwrap());
        assert!(list(&db).unwrap().is_empty());
        let timeline = store::timeline(&db).unwrap();
        assert_eq!(timeline.len(), 1);
        assert!(timeline[0].is_replay());
        assert!(store::bookmarks(&db).unwrap()[0].is_replay());
    }
}
