// Read the local activity archive without enlarging the regularly polled snapshot.
use crate::{model::Activity, workspace::error, App};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::State;
type Result<T> = std::result::Result<T, String>;

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
pub struct Query {
    text: String,
    matches: Vec<String>,
    platform: String,
    kind: String,
    from: Option<i64>,
    until: Option<i64>,
    offset: u32,
}
#[derive(Serialize)]
pub struct Results {
    items: Vec<Activity>,
    total: usize,
}
const PAGE: usize = 40;
fn find(db: &Connection, q: Query) -> Result<Results> {
    if q.text.len() > 2000 || q.matches.len() > 5000 {
        return Err("搜索条件过长".into());
    }
    let mut stmt=db.prepare("
      WITH pool AS (
        SELECT id,published,data FROM activities
        UNION ALL
        SELECT c.activity_id,json_extract(c.data,'$.publishedAt'),c.data FROM short_catalog c
          JOIN sources s ON c.source_id=s.id
          WHERE json_extract(s.data,'$.enabled')=1
            AND NOT EXISTS (SELECT 1 FROM activities a WHERE a.id=c.activity_id)
          GROUP BY c.activity_id
      )
      SELECT p.data FROM pool p LEFT JOIN translations t ON t.activity_id=p.id
      WHERE NOT EXISTS (SELECT 1 FROM media_availability a WHERE a.id=p.id AND a.reason IS NOT NULL)
      AND (?1 IS NULL OR p.published>=?1) AND (?2 IS NULL OR p.published<?2)
      AND (?3='' OR json_extract(p.data,'$.platform')=?3)
      AND (?4='' OR json_extract(p.data,'$.kind')=?4)
      AND (?5='' OR instr(lower(p.id),?5)>0
        OR instr(lower(json_extract(p.data,'$.title')),?5)>0
        OR instr(lower(json_extract(p.data,'$.summary')),?5)>0
        OR instr(lower(json_extract(p.data,'$.url')),?5)>0
        OR instr(lower(json_extract(p.data,'$.publisher')),?5)>0
        OR instr(lower(json_extract(t.data,'$.text')),?5)>0
        OR EXISTS (SELECT 1 FROM translation_variants v WHERE v.activity_id=p.id AND instr(lower(json_extract(v.data,'$.text')),?5)>0)
        OR EXISTS (SELECT 1 FROM json_each(p.data,'$.memberIds') m JOIN json_each(?6) ids ON ids.value=m.value))
      ORDER BY p.published DESC,p.id DESC").map_err(error)?;
    let mut rows = stmt
        .query(params![
            q.from,
            q.until,
            q.platform,
            q.kind,
            q.text.trim().to_lowercase(),
            serde_json::to_string(&q.matches).map_err(error)?
        ])
        .map_err(error)?;
    let mut items = Vec::new();
    let mut total = 0;
    while let Some(row) = rows.next().map_err(error)? {
        if total >= q.offset as usize && items.len() < PAGE {
            items.push(
                serde_json::from_str(&row.get::<_, String>(0).map_err(error)?).map_err(error)?,
            );
        }
        total += 1;
    }
    Ok(Results { items, total })
}

#[tauri::command]
pub async fn search_history(app: State<'_, Arc<App>>, query: Query) -> Result<Results> {
    let path = crate::backup::origin(&app)?;
    tokio::task::spawn_blocking(move || {
        let db =
            Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(error)?;
        find(&db, query)
    })
    .await
    .map_err(error)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn searches_outside_the_timeline_and_preserves_order() {
        let db = crate::store::open(std::path::Path::new(":memory:"), &[]).unwrap();
        for i in 1..=402 {
            let id = format!("x:{i}");
            let row = serde_json::json!({"id":id,"publishedAt":i,"receivedAt":i,"publisher":"tester","role":"official","summary":"","title":"test","url":"https://x.com/","kind":"post","platform":"x","memberIds":["m"]});
            db.execute(
                "INSERT INTO activities VALUES(?1,?2,?2,?3)",
                params![id, i, row.to_string()],
            )
            .unwrap();
        }
        assert_eq!(crate::store::timeline(&db).unwrap().len(), 350);
        db.execute(
            "INSERT INTO translations VALUES('x:1','{\"text\":\"找到旧文\"}')",
            [],
        )
        .unwrap();
        let page = find(
            &db,
            Query {
                text: "旧文".into(),
                ..Query::default()
            },
        )
        .unwrap();
        assert_eq!(page.items[0].id, "x:1");
        let page = find(
            &db,
            Query {
                text: "别名".into(),
                matches: vec!["m".into()],
                until: Some(50),
                offset: 40,
                ..Query::default()
            },
        )
        .unwrap();
        assert_eq!((page.total, page.items.len()), (49, 9));
        assert_eq!(page.items[8].id, "x:1");
    }
}
