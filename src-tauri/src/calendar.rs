use crate::{model::Activity, App};
use chrono::{Datelike, Months, NaiveDate, NaiveTime};
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
use tauri::State;

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Personal,
    Birthday,
    Debut,
}

impl Kind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Personal => "personal",
            Self::Birthday => "birthday",
            Self::Debut => "debut",
        }
    }
}

#[derive(Debug, PartialEq, Deserialize, Serialize)]
pub struct CalendarDraft {
    kind: Kind,
    title: String,
    time: Option<String>,
    #[serde(default, rename = "memberIds")]
    member_ids: Vec<String>,
    #[serde(default)]
    avatar: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct CalendarEntry {
    id: i64,
    date: String,
    #[serde(flatten)]
    draft: CalendarDraft,
}

type CalendarMonth = BTreeMap<String, Vec<CalendarEntry>>;

pub fn migrate(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS calendar_entries (
             id INTEGER PRIMARY KEY AUTOINCREMENT,
             date TEXT NOT NULL,
             kind TEXT NOT NULL CHECK(kind IN ('personal','birthday','debut')),
             title TEXT NOT NULL,
             time TEXT
         );
         CREATE INDEX IF NOT EXISTS calendar_entries_date ON calendar_entries(date);",
    )?;
    if !tx.column_exists(None, "calendar_entries", "member_ids")? {
        tx.execute_batch(
            "ALTER TABLE calendar_entries ADD COLUMN member_ids TEXT NOT NULL DEFAULT '[]';
                          ALTER TABLE calendar_entries ADD COLUMN avatar TEXT;",
        )?;
    }
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS calendar_lives(id TEXT PRIMARY KEY, data TEXT NOT NULL);",
    )?;
    if tx.execute(
        "INSERT OR IGNORE INTO config VALUES('calendar_entries_v1', '1')",
        [],
    )? > 0
    {
        tx.execute(
            "INSERT INTO calendar_entries(date, kind, title, time)
             SELECT d.date, 'personal', json_extract(e.value, '$.title'), json_extract(e.value, '$.time')
             FROM calendar_days d, json_each(d.entries) e
             ORDER BY d.date, e.key",
            [],
        )?;
    }
    Ok(())
}

fn parse_date(date: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .filter(|value| date.len() == 10 && value.format("%Y-%m-%d").to_string() == date)
        .ok_or_else(|| "日期无效".into())
}

fn load_month(db: &Connection, month: &str) -> Result<CalendarMonth, String> {
    let start = parse_date(&format!("{month}-01"))?;
    let end = start.checked_add_months(Months::new(1)).ok_or("月份无效")?;
    let last = end.pred_opt().ok_or("月份无效")?;
    let mut query = db
        .prepare(
            "SELECT id, date, kind, title, time, member_ids, avatar FROM calendar_entries
             WHERE (date >= ?1 AND date < ?2)
                OR (date < ?1 AND kind != 'personal' AND substr(date, 6, 2) = ?3)
             ORDER BY time, id",
        )
        .map_err(|error| error.to_string())?;
    let rows = query
        .query_map(
            [
                start.to_string(),
                end.to_string(),
                start.format("%m").to_string(),
            ],
            |row| {
                Ok((
                    row.get(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get(3)?,
                    row.get(4)?,
                    row.get::<_, String>(5)?,
                    row.get(6)?,
                ))
            },
        )
        .map_err(|error| error.to_string())?;
    let mut entries = CalendarMonth::new();
    for row in rows {
        let (id, date, kind, title, time, ids, avatar) = row.map_err(|error| error.to_string())?;
        let kind = match kind.as_str() {
            "personal" => Kind::Personal,
            "birthday" => Kind::Birthday,
            "debut" => Kind::Debut,
            _ => return Err("事项类型无效".into()),
        };
        let original = parse_date(&date)?;
        let day = original.with_year(start.year()).unwrap_or(last);
        entries
            .entry(day.to_string())
            .or_default()
            .push(CalendarEntry {
                id,
                date,
                draft: CalendarDraft {
                    kind,
                    title,
                    time,
                    member_ids: serde_json::from_str(&ids).map_err(|e| e.to_string())?,
                    avatar,
                },
            });
    }
    Ok(entries)
}

fn write_entry(
    db: &Connection,
    date: &str,
    id: Option<i64>,
    entry: CalendarDraft,
) -> Result<(), String> {
    parse_date(date)?;
    let title = entry.title.trim();
    if title.is_empty() || title.chars().count() > 200 {
        return Err("事项标题需填写 1 至 200 个字符".into());
    }
    if let Some(time) = &entry.time {
        if !NaiveTime::parse_from_str(time, "%H:%M")
            .is_ok_and(|value| value.format("%H:%M").to_string() == *time)
        {
            return Err("事项时间无效".into());
        }
    }
    if entry.member_ids.len() > 256
        || entry
            .member_ids
            .iter()
            .any(|id| id.is_empty() || id.len() > 256)
    {
        return Err("成员选择无效".into());
    }
    if entry
        .avatar
        .as_ref()
        .is_some_and(|url| url.len() > 65536 || !url.starts_with("data:image/jpeg;base64,"))
    {
        return Err("头像格式或大小无效".into());
    }
    let ids = serde_json::to_string(&entry.member_ids).map_err(|e| e.to_string())?;
    let kind = entry.kind.as_str();
    if let Some(id) = id {
        let original: String = db
            .query_row(
                "SELECT date FROM calendar_entries WHERE id = ?1",
                [id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| error.to_string())?
            .ok_or("日历事项已不存在")?;
        // Editing a later occurrence retains the date of the series. A personal entry is only for the selected day.
        let date = if entry.kind == Kind::Personal {
            date
        } else {
            &original
        };
        db.execute(
            "UPDATE calendar_entries SET date = ?1, kind = ?2, title = ?3, time = ?4, member_ids = ?5, avatar = ?6 WHERE id = ?7",
            params![date, kind, title, entry.time, ids, entry.avatar, id],
        )
    } else {
        db.execute(
            "INSERT INTO calendar_entries(date, kind, title, time, member_ids, avatar) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![date, kind, title, entry.time, ids, entry.avatar],
        )
    }
    .map_err(|error| error.to_string())?;
    Ok(())
}

// Store the scheduled start separately from personal notes and replay publication times.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Live {
    id: String,
    title: String,
    url: String,
    member_ids: Vec<String>,
    published_at: i64,
}

impl From<&Activity> for Live {
    fn from(a: &Activity) -> Self {
        Self {
            id: a.id.clone(),
            title: a.title.clone(),
            url: a.url.clone(),
            member_ids: a.member_ids.clone(),
            published_at: a.published_at,
        }
    }
}

fn save_live(db: &Connection, live: &Live) -> Result<(), String> {
    let data = serde_json::to_string(live).map_err(|e| e.to_string())?;
    db.execute("INSERT INTO calendar_lives VALUES (?1,?2) ON CONFLICT(id) DO UPDATE SET data=excluded.data", params![live.id,data])
        .map_err(|e|e.to_string())?;
    Ok(())
}

pub fn followed(db: &Connection, activities: &[Activity]) -> Result<Vec<Live>, String> {
    let mut query = db
        .prepare("SELECT data FROM calendar_lives")
        .map_err(|e| e.to_string())?;
    let rows = query
        .query_map([], |row| row.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut items = Vec::new();
    for row in rows {
        let data = row.map_err(|e| e.to_string())?;
        items.push(serde_json::from_str::<Live>(&data).map_err(|e| e.to_string())?);
    }
    if items.is_empty() {
        return Ok(items);
    }
    let upcoming: BTreeMap<_, _> = activities
        .iter()
        .filter(|a| {
            a.kind == "live" && a.live_status.as_deref() == Some("upcoming") && !a.date_unknown
        })
        .map(|a| (&a.id, a))
        .collect();
    for item in &mut items {
        if let Some(&activity) = upcoming.get(&item.id) {
            let latest = Live::from(activity);
            if latest != *item {
                save_live(db, &latest)?;
                *item = latest;
            }
        }
    }
    items.sort_by_key(|item| item.published_at);
    Ok(items)
}

#[tauri::command]
pub fn set_calendar_live(app: State<'_, Arc<App>>, live: Live, follow: bool) -> Result<(), String> {
    let db = app.db()?;
    if follow {
        if live.id.is_empty() || live.published_at <= 0 || !live.url.starts_with("https://") {
            return Err("无效的直播场次".into());
        }
        save_live(&db, &live)
    } else {
        db.execute("DELETE FROM calendar_lives WHERE id=?1", [live.id])
            .map_err(|e| e.to_string())?;
        Ok(())
    }
}

#[tauri::command]
pub fn calendar_month(app: State<'_, Arc<App>>, month: String) -> Result<CalendarMonth, String> {
    let db = app.db()?;
    load_month(&db, &month)
}

#[tauri::command]
pub fn save_calendar_entry(
    app: State<'_, Arc<App>>,
    date: String,
    id: Option<i64>,
    entry: CalendarDraft,
) -> Result<CalendarMonth, String> {
    let mut db = app.db()?;
    let tx = db.transaction().map_err(|error| error.to_string())?;
    write_entry(&tx, &date, id, entry)?;
    let month = load_month(&tx, &date[..7])?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(month)
}

#[tauri::command]
pub fn delete_calendar_entry(
    app: State<'_, Arc<App>>,
    month: String,
    id: i64,
) -> Result<CalendarMonth, String> {
    let mut db = app.db()?;
    let tx = db.transaction().map_err(|error| error.to_string())?;
    tx.execute("DELETE FROM calendar_entries WHERE id = ?1", [id])
        .map_err(|error| error.to_string())?;
    let entries = load_month(&tx, &month)?;
    tx.commit().map_err(|error| error.to_string())?;
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_reschedule_preserves_notes_and_original_date_after_replay() {
        let db = crate::store::open(std::path::Path::new(":memory:"), &[]).unwrap();
        let draft = CalendarDraft {
            kind: Kind::Birthday,
            title: "联动".into(),
            time: None,
            member_ids: vec!["a".into(), "b".into()],
            avatar: Some("data:image/jpeg;base64,AA==".into()),
        };
        write_entry(&db, "2026-12-18", None, draft).unwrap();
        let mut a:Activity=serde_json::from_value(serde_json::json!({
            "id":"youtube:test","platform":"youtube","kind":"live","title":"A","summary":"","publisher":"A",
            "role":"official","memberIds":["a"],"url":"https://youtube.com/watch?v=test",
            "liveStatus":"upcoming","publishedAt":1797552000,"receivedAt":42
        })).unwrap();
        save_live(&db, &Live::from(&a)).unwrap();
        save_live(&db, &Live::from(&a)).unwrap();
        a.published_at += 86400;
        let expected = vec![Live::from(&a)];
        assert_eq!(followed(&db, &[a.clone()]).unwrap(), expected);
        assert_eq!(followed(&db, &[]).unwrap(), expected);
        a.live_status = Some("ended".into());
        a.published_at += 86400;
        assert_eq!(followed(&db, &[a]).unwrap(), expected);
        db.execute("DELETE FROM calendar_lives", []).unwrap();
        assert!(followed(&db, &[]).unwrap().is_empty());
        let next = load_month(&db, "2027-12").unwrap();
        let entry = &next["2027-12-18"][0].draft;
        assert_eq!(entry.member_ids, ["a", "b"]);
        assert!(entry.avatar.is_some());
    }

    #[test]
    fn legacy_entries_are_preserved_and_anniversaries_repeat_without_duplicates() {
        let directory =
            std::env::temp_dir().join(format!("holobox-calendar-{}", std::process::id()));
        std::fs::create_dir(&directory).unwrap();
        let path = directory.join("calendar.sqlite");
        let db = crate::store::open(&path, &[]).unwrap();
        db.execute("DELETE FROM config WHERE key = 'calendar_entries_v1'", [])
            .unwrap();
        db.execute(
            "INSERT INTO calendar_days(date, entries) VALUES (?1, ?2)",
            ["2028-02-29", r#"[{"title":"旧版直播切片","time":"18:30"}]"#],
        )
        .unwrap();
        drop(db);

        let db = crate::store::open(&path, &[]).unwrap();
        let entry = |kind, title: &str| CalendarDraft {
            kind,
            title: title.into(),
            time: Some("18:30".into()),
            member_ids: vec![],
            avatar: None,
        };
        write_entry(
            &db,
            "2028-02-29",
            None,
            entry(Kind::Birthday, "  主播生日  "),
        )
        .unwrap();
        write_entry(&db, "2028-03-01", None, entry(Kind::Debut, "主播出道")).unwrap();
        assert!(write_entry(&db, "2027-02-29", None, entry(Kind::Personal, "无效日期")).is_err());
        assert!(write_entry(&db, "2028-02-29", None, entry(Kind::Personal, " ")).is_err());
        drop(db);

        let db = crate::store::open(&path, &[]).unwrap();
        let feb = load_month(&db, "2028-02").unwrap();
        assert_eq!(feb["2028-02-29"].len(), 2);
        assert_eq!(
            feb["2028-02-29"][0].draft,
            entry(Kind::Personal, "旧版直播切片")
        );
        let next_feb = load_month(&db, "2029-02").unwrap();
        let birthday = &next_feb["2029-02-28"][0];
        assert_eq!(next_feb["2029-02-28"].len(), 1);
        assert_eq!(birthday.draft, entry(Kind::Birthday, "主播生日"));
        assert_eq!(
            load_month(&db, "2029-03").unwrap()["2029-03-01"][0]
                .draft
                .kind,
            Kind::Debut
        );
        assert!(load_month(&db, "2027-02").unwrap().is_empty());
        write_entry(
            &db,
            "2029-02-28",
            Some(birthday.id),
            entry(Kind::Debut, "已改名"),
        )
        .unwrap();
        assert_eq!(
            load_month(&db, "2032-02").unwrap()["2032-02-29"][0].draft,
            entry(Kind::Debut, "已改名")
        );
        drop(db);
        std::fs::remove_dir_all(directory).unwrap();
    }
}
