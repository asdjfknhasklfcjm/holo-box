//! A locked screen or a hidden WKWebView can stop the UI's 30-second timer.
//! Check the paired local collector only. Never trigger upstream sync, change
//! subscriptions, or send notifications from this task.
use crate::{now, offline, store, App, Snapshot};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

pub fn with_activity_hint(mut status: Value, db: &Connection) -> Value {
    // Both lookups use the rowid index. They are a cheap invalidation hint,
    // not a version number. Also refresh periodically for in-place changes.
    let ids = db.query_row(
        "SELECT (SELECT max(rowid) FROM activities), (SELECT max(rowid) FROM live_events)",
        [],
        |r| Ok((r.get::<_, Option<i64>>(0)?, r.get::<_, Option<i64>>(1)?)),
    );
    if let (Ok((events, live)), Ok(prefs)) = (ids, store::settings_revision(db)) {
        status["activityHint"] = json!([events, live, prefs]);
    }
    status
}

pub fn stale(app: &App, at: i64) -> bool {
    let last = app.last_foreground.load(Ordering::Acquire);
    !(0..75).contains(&at.saturating_sub(last))
}

#[derive(Default)]
pub(crate) struct Idle {
    last: Option<(Value, i64)>,
}

impl Idle {
    pub(crate) async fn tick(&mut self, app: &App, at: i64) -> Result<bool, String> {
        if !stale(app, at) {
            self.last = None;
            return Ok(false);
        }
        let Some(service) = &app.collector else {
            return Ok(false);
        };
        let status = service.get::<Value>("status").await?;
        let Some(hint) = status.get("activityHint").filter(|v| v.is_array()) else {
            // A prior collector version still serves the foreground as usual.
            return Ok(false);
        };
        if self.last.as_ref().is_some_and(|(previous, then)| {
            previous == hint && (0..1800).contains(&at.saturating_sub(*then))
        }) {
            return Ok(false);
        }
        // Yield to foreground requests and restores. Only this bounded local
        // read and cache update are serialized with them, not the status poll.
        let Ok(_serial) = app.snapshot_sync.try_lock() else {
            return Ok(false);
        };
        if !stale(app, at) {
            return Ok(false);
        }
        let Ok(snapshot) =
            tokio::time::timeout(Duration::from_secs(2), service.get::<Snapshot>("snapshot")).await
        else {
            return Ok(false);
        };
        let snapshot = snapshot?;
        offline::cache(&*app.db()?, &snapshot)?;
        self.last = Some((hint.clone(), at));
        Ok(true)
    }
}

pub async fn run(app: Arc<App>) {
    let mut idle = Idle::default();
    loop {
        tokio::time::sleep(Duration::from_secs(60)).await;
        // A failed probe does not invalidate the previous offline snapshot
        // or acknowledge the new hint. Retry it on the next tick.
        let _ = idle.tick(&app, now()).await;
    }
}
