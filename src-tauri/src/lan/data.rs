//! Sync individual user choices, never a database, URL template, token or activity history.
//! Each scope has a separate commit and cursor in its own SQLite database.
use super::*;
use crate::{
    model::{Activity, Member, Preset, Source},
    store,
};
use rusqlite::{params, Connection};
use sha2::{Digest, Sha256};

pub type Records = BTreeMap<String, Value>;
type Index = BTreeMap<String, String>;
const UI: &str = "lan_ui";
const SEEN: &str = "lan_ui_seen";
const FAN: &str = "fan_personal_v1";
const KEYS: &[&str] = &[
    "hb-language",
    "holo-theme",
    "hb-time",
    "hb-density",
    "hb-reading",
    "hb-motion",
    "hb-member-palette",
    "hb-palette-rotation",
    "hb-start",
    "holo-video-layout",
    "holo-replay-layout",
];

#[derive(Copy, Clone, Serialize, Deserialize, PartialEq)]
pub enum Scope {
    Shared,
    Personal,
}
impl Scope {
    fn key(self) -> &'static str {
        match self {
            Self::Shared => "lan_shared_base",
            Self::Personal => "lan_personal_base",
        }
    }
}
#[derive(Serialize, Deserialize, Default)]
struct Base {
    peer: String,
    index: Index,
    #[serde(default)]
    bindings: Index,
}
#[derive(Serialize, Deserialize)]
pub struct Push {
    pub scope: Scope,
    head: Index,
    // Keep the boolean source marks in head/before for RC1 peers. Only
    // peers exchanging this second index may change an existing binding.
    #[serde(default)]
    bindings: Option<Index>,
    changes: BTreeMap<String, Change>,
    prefer: bool,
}
#[derive(Serialize, Deserialize)]
struct Change {
    before: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    before_binding: Option<String>,
    value: Option<Value>,
}
#[derive(Serialize, Deserialize)]
pub struct Pull {
    patch: BTreeMap<String, Option<Value>>,
    pub conflicts: usize,
    #[serde(default)]
    sync_bindings: bool,
}

fn mark(key: &str, value: &Value) -> String {
    if key.starts_with("source/") {
        return value["enabled"].to_string();
    }
    // A refresh of the metadata or image is not a new bookmark.
    if key.starts_with("book/")
        || key.starts_with("art/")
        || key.starts_with("fan/")
        || key.starts_with("member/")
    {
        return "1".into();
    }
    hex::encode(Sha256::digest(value.to_string().as_bytes()))
}
fn index(rows: &Records) -> Index {
    rows.iter().map(|(k, v)| (k.clone(), mark(k, v))).collect()
}
fn bindings(rows: &Records) -> Index {
    rows.iter()
        .filter(|(key, _)| key.starts_with("source/"))
        .map(|(key, value)| {
            let binding = json!([value["memberId"], value["role"]]);
            (key.clone(), binding.to_string())
        })
        .collect()
}
pub fn ui(db: &Connection, observed: &Value, init: bool) -> Result<Records> {
    let mut prefs: Records = config(db, UI)?;
    let mut seen: Records = config(db, SEEN)?;
    for &key in KEYS {
        let value = json!(observed[key].as_str().unwrap_or_default());
        if init || seen.get(key) != Some(&value) {
            prefs.insert(key.into(), value.clone());
        }
        seen.insert(key.into(), value);
    }
    if init || config::<Records>(db, SEEN)? != seen {
        set_config(db, SEEN, &seen)?;
        set_config(db, UI, &prefs)?;
    }
    Ok(prefs)
}

fn read(db: &Connection, scope: Scope) -> Result<Records> {
    let mut rows = Records::new();
    if scope == Scope::Personal {
        for (k, v) in config::<Records>(db, UI)? {
            if KEYS.contains(&k.as_str()) {
                rows.insert(format!("ui/{k}"), v);
            }
        }
        if let Some(saved) = config::<Value>(db, FAN)?["saved"].as_object() {
            for (k, v) in saved {
                rows.insert(format!("fan/{k}"), v.clone());
            }
        }
        return Ok(rows);
    }
    let settings = store::settings(db)?;
    for id in &settings.favorites {
        rows.insert(format!("oshi/{id}"), Value::Bool(true));
    }
    for p in settings.presets {
        rows.insert(format!("preset/{}", p.id), json!(p));
    }
    for source in store::sources(db)? {
        if source.kind == "schedule" {
            continue;
        }
        let mut s = Source::new(
            &source.kind,
            source.member_id,
            &source.label,
            &source.account,
            &source.role,
        );
        s.enabled = source.enabled;
        s.publisher = source.publisher;
        rows.insert(format!("source/{}", s.id), json!(s));
    }
    for (prefix,sql) in [
        ("member","SELECT id,data FROM custom_members"),
        ("book","SELECT activity_id,data FROM bookmarks ORDER BY rowid"),
        ("art","SELECT id,json_object('work',json(data),'at',saved_at,'matches',json((SELECT json_group_array(json_array(member,tag)) FROM art_matches WHERE id=a.id))) FROM art_items a WHERE saved_at>0"),
    ] {
        let mut stmt=db.prepare(sql).map_err(error)?;
        for row in stmt.query_map([],|r| Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).map_err(error)? {
            let (id,text)=row.map_err(error)?;
            rows.insert(format!("{prefix}/{id}"),serde_json::from_str(&text).map_err(error)?);
        }
    }
    Ok(rows)
}
fn decode<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(error)
}
fn put(
    db: &Connection,
    scope: Scope,
    patch: BTreeMap<String, Option<Value>>,
    official: &[Member],
    sync_bindings: bool,
) -> Result<()> {
    if patch.is_empty() {
        return Ok(());
    }
    let mut settings = store::settings(db)?;
    let mut settings_dirty = false;
    let mut ui: Records = config(db, UI)?;
    let mut fan: Value = config(db, FAN)?;
    let mut fan_dirty = false;
    for (k, value) in patch {
        let (kind, id) = k.split_once('/').ok_or("record")?;
        if id.is_empty()
            || id.len() > 512
            || id.chars().any(char::is_control)
            || matches!(id, "__proto__" | "constructor" | "prototype")
            || (scope == Scope::Personal) != matches!(kind, "fan" | "ui")
        {
            return Err("record".into());
        }
        match (kind, value) {
            ("ui", Some(v))
                if KEYS.contains(&id) && v.as_str().is_some_and(|s| s.len() <= 16384) =>
            {
                ui.insert(id.into(), v);
            }
            ("fan", v) => {
                if let Some(v) = v {
                    if !crate::fan::valid_saved_entry(id, &v) {
                        return Err("fan".into());
                    }
                    fan["saved"][id] = v;
                } else if let Some(m) = fan["saved"].as_object_mut() {
                    m.remove(id);
                }
                fan_dirty = true;
            }
            ("oshi", v) => {
                settings.favorites.retain(|x| x != id);
                if v.is_some() {
                    settings.favorites.push(id.into());
                }
                settings_dirty = true;
            }
            ("preset", v) => {
                settings.presets.retain(|p| p.id != id);
                if let Some(v) = v {
                    let p: Preset = decode(v)?;
                    if p.id != id {
                        return Err("preset".into());
                    }
                    settings.presets.push(p);
                }
                settings_dirty = true;
            }
            ("book", Some(v)) => {
                let item: Activity = decode(v)?;
                if item.id != id
                    || !item.url.starts_with("https://")
                    || !matches!(item.platform.as_str(), "x" | "youtube" | "bilibili")
                {
                    return Err("book".into());
                }
                db.execute(
                    "INSERT OR IGNORE INTO bookmarks VALUES(?1,?2)",
                    params![id, json!(item).to_string()],
                )
                .map_err(error)?;
                db.execute("DELETE FROM bookmark_restore WHERE activity_id=?1", [id])
                    .map_err(error)?;
            }
            ("book", None) => {
                db.execute("INSERT OR REPLACE INTO bookmark_restore SELECT * FROM bookmarks WHERE activity_id=?1",[id]).map_err(error)?;
                db.execute("DELETE FROM bookmarks WHERE activity_id=?1", [id])
                    .map_err(error)?;
            }
            ("art", None) => {
                db.execute("UPDATE art_items SET saved_at=0 WHERE id=?1", [id])
                    .map_err(error)?;
            }
            ("art", Some(v)) => {
                if !crate::gallery::valid_saved_work(id, &v["work"]) {
                    return Err("art".into());
                }
                let at = v["at"].as_i64().filter(|at| *at > 0).ok_or("art")?;
                db.execute("INSERT INTO art_items(id,data,saved_at) VALUES(?1,?2,?3) ON CONFLICT(id) DO UPDATE SET saved_at=excluded.saved_at",params![id,v["work"].to_string(),at]).map_err(error)?;
                for (member, tag) in decode::<Vec<(String, String)>>(v["matches"].clone())? {
                    db.execute(
                        "INSERT OR IGNORE INTO art_matches VALUES(?1,?2,?3,?4,?5)",
                        params![
                            member,
                            v["work"]["source"].as_str(),
                            tag,
                            id,
                            v["work"]["published"].as_i64()
                        ],
                    )
                    .map_err(error)?;
                }
            }
            ("member", Some(v)) => {
                let m: Member = decode(v)?;
                if m.id != id
                    || m.group != "自订主播"
                    || !id.starts_with("custom:")
                    || !m.profile.starts_with("https://")
                {
                    return Err("member".into());
                }
                db.execute(
                    "INSERT OR IGNORE INTO custom_members VALUES(?1,?2)",
                    params![id, json!(m).to_string()],
                )
                .map_err(error)?;
            }
            ("source", Some(v)) => {
                let s: Source = decode(v)?;
                let valid = match s.kind.as_str() {
                    "youtube" | "x" => s
                        .account
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_')),
                    "biliLive" | "biliVideo" | "biliDynamic" => {
                        s.account.bytes().all(|b| b.is_ascii_digit())
                    }
                    "biliCollection" => s
                        .account
                        .split_once('/')
                        .is_some_and(|(a, b)| a.parse::<u64>().is_ok() && b.parse::<u64>().is_ok()),
                    _ => false,
                };
                let mut fresh = Source::new(&s.kind, s.member_id, &s.label, &s.account, &s.role);
                if !valid
                    || fresh.id != id
                    || s.account.is_empty()
                    || s.account.len() > 128
                    || !matches!(s.role.as_str(), "creator" | "official" | "fan")
                {
                    return Err("source".into());
                }
                fresh.enabled = s.enabled;
                fresh.publisher = s.publisher;
                store::sync_source(db, fresh, sync_bindings)?;
            }
            // Physical removal of a source is never propagated. Its enabled flag is portable.
            ("member" | "source", None) => {}
            _ => return Err("record".into()),
        }
    }
    if settings_dirty {
        store::write_settings(db, &settings, official)?;
    }
    if scope == Scope::Personal {
        set_config(db, UI, &ui)?;
    }
    if fan_dirty {
        if fan.to_string().len() > 4_000_000 {
            return Err("capacity".into());
        }
        set_config(db, FAN, &fan)?;
    }
    Ok(())
}

pub fn push(db: &Connection, scope: Scope, id: &str, prefer: bool) -> Result<Push> {
    let base: Base = config(db, scope.key())?;
    let first = base.peer != id;
    let mut previous = if first { Index::new() } else { base.index };
    let records = read(db, scope)?;
    let head = index(&records);
    let bindings = bindings(&records);
    let mut changes = BTreeMap::new();
    for (key, value) in records {
        let before = previous.remove(&key);
        let before_binding = if first {
            None
        } else {
            base.bindings.get(&key).cloned()
        };
        if before.as_ref() != head.get(&key) || before_binding.as_ref() != bindings.get(&key) {
            changes.insert(
                key,
                Change {
                    before,
                    before_binding,
                    value: Some(value),
                },
            );
        }
    }
    for (key, hash) in previous {
        if !key.starts_with("member/") && !key.starts_with("source/") {
            changes.insert(
                key,
                Change {
                    before: Some(hash),
                    before_binding: None,
                    value: None,
                },
            );
        }
    }
    Ok(Push {
        scope,
        head,
        bindings: Some(bindings),
        changes,
        prefer: first && prefer,
    })
}
#[cfg(desktop)]
pub fn merge(db: &Connection, request: Push, official: &[Member]) -> Result<Pull> {
    let rows = read(db, request.scope)?;
    let current = index(&rows);
    let sync_bindings = request.bindings.is_some();
    let remote_bindings = request.bindings.unwrap_or_default();
    let local_bindings = if sync_bindings {
        bindings(&rows)
    } else {
        Index::new()
    };
    let mut conflicts = 0;
    let mut patch = BTreeMap::new();
    for (key, change) in request.changes {
        let here = current.get(&key);
        let binding = local_bindings.get(&key);
        let same_binding = binding == remote_bindings.get(&key);
        if here == request.head.get(&key) && same_binding {
            continue;
        }
        // Deletions require a previously synchronized record. Never infer them
        // from an empty installation or the first scan after pairing.
        if change.value.is_none() && change.before.is_none() {
            return Err("delete".into());
        }
        // An upgraded client has a previous switch but no previous binding.
        // Preserve a pending switch edit only if both bindings already agree.
        let unchanged_binding = binding == change.before_binding.as_ref()
            || (change.before_binding.is_none() && change.before.is_some() && same_binding);
        if (here == change.before.as_ref() && unchanged_binding)
            || (request.prefer
                && (key.starts_with("ui/")
                    || key.starts_with("source/")
                    || key.starts_with("preset/")))
        {
            patch.insert(key, change.value);
        } else {
            conflicts += 1
        }
    }
    let after = if patch.is_empty() {
        rows
    } else {
        put(db, request.scope, patch, official, sync_bindings)?;
        read(db, request.scope)?
    };
    let mut remote = request.head;
    let after_bindings = if sync_bindings {
        bindings(&after)
    } else {
        Index::new()
    };
    let mut patch = BTreeMap::new();
    for (key, value) in after {
        if remote.remove(&key) != Some(mark(&key, &value))
            || remote_bindings.get(&key) != after_bindings.get(&key)
        {
            patch.insert(key, Some(value));
        }
    }
    for key in remote.into_keys() {
        patch.insert(key, None);
    }
    Ok(Pull {
        patch,
        conflicts,
        sync_bindings,
    })
}
pub fn accept(
    db: &Connection,
    id: &str,
    sent: &Push,
    answer: Pull,
    official: &[Member],
) -> Result<()> {
    // No transaction is held over the network. A tap while a reply was in
    // flight must remain dirty for the next pass, never be silently overwritten.
    let current = read(db, sent.scope)?;
    if index(&current) != sent.head || sent.bindings.as_ref() != Some(&bindings(&current)) {
        return Err("changed".into());
    }
    put(db, sent.scope, answer.patch, official, answer.sync_bindings)?;
    let rows = read(db, sent.scope)?;
    let next = Base {
        peer: id.into(),
        index: index(&rows),
        bindings: if answer.sync_bindings {
            bindings(&rows)
        } else {
            Index::new()
        },
    };
    set_config(db, sent.scope.key(), &next)
}
