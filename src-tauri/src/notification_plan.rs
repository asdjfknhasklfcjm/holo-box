//! Plan only confirmed, explicitly followed local reminders. No speculative
//! stream alerts, polling in a service, timers kept alive or push identifiers.
use crate::{
    locale::Language,
    workspace::{banner_allowed, AlertRules},
};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub(crate) struct Reminder {
    pub key: String,
    pub at: i64,
    pub expires: i64,
    pub title: String,
    pub body: String,
}

fn prepare(mut rows: Vec<Reminder>, rules: &AlertRules, now: i64, lang: Language) -> Vec<Reminder> {
    rows.retain(|r| {
        r.at > now
            && r.expires > r.at
            && r.key.starts_with("project:")
            && r.key.len() <= 1024
            && !r.key.chars().any(char::is_control)
            && banner_allowed(rules, r.at, r.at)
    });
    rows.sort_by(|a, b| (a.at, &a.key).cmp(&(b.at, &b.key)));
    let mut keys = std::collections::HashSet::new();
    rows.retain(|r| keys.insert(r.key.clone()));
    // Leave room for other local notifications. Fill freed slots on resume.
    rows.truncate(48);
    for item in &mut rows {
        // A system clock or language change replaces the existing request.
        // Hidden text must never reach the platform's scheduled payload.
        if rules.hide_body {
            item.title = lang.reminder().to_owned();
            item.body = lang.message().to_owned();
        } else {
            item.title = lang.notice(&item.title).chars().take(144).collect();
            item.body = lang.notice(&item.body).chars().take(300).collect();
        }
    }
    rows
}

#[cfg(mobile)]
static WAKE: tokio::sync::Notify = tokio::sync::Notify::const_new();
#[cfg(mobile)]
pub(crate) fn changed() {
    WAKE.notify_one();
}

#[cfg(mobile)]
fn snapshot(app: &crate::App) -> Result<serde_json::Value, String> {
    let stamp = crate::model::now();
    let db = app.db()?;
    let rules: AlertRules = crate::workspace::config(&db, "alert_rules_v1")?;
    let mut rows = crate::projects::future_reminders(&db, stamp)?;
    rows.extend(crate::games::future_reminders(&db, stamp)?);
    let mut filtered = Vec::new();
    for r in prepare(rows, &rules, stamp, crate::locale::current()) {
        if !crate::workspace::already_sent(&db, &r.key)? {
            filtered.push(r)
        }
    }
    Ok(serde_json::json!({"rows":filtered,"quiet":rules.quiet}))
}

#[cfg(mobile)]
pub(crate) async fn run(app: std::sync::Arc<crate::App>) {
    use std::time::Duration;
    let Ok(gui) = crate::native::handle() else {
        return;
    };
    loop {
        // Never request authorization in the background. If we do not have
        // current rules, clear obsolete messages instead of guessing.
        let payload = if crate::native::notification_permission(false).await == Ok(2) {
            snapshot(&app).ok()
        } else {
            None
        }
        .unwrap_or_else(|| serde_json::json!({"rows":[]}));
        let success = tauri_plugin_holo_portable::call(gui, "planReminders", payload)
            .await
            .is_ok_and(|v| v["ok"] == true);
        tokio::select! {
            _=WAKE.notified()=>{},
            _=tokio::time::sleep(Duration::from_secs(if success{300}else{60}))=>{}
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn reminder(i: i64) -> Reminder {
        Reminder {
            key: format!("project:sample::live:{i}"),
            at: i,
            expires: i + 1800,
            title: "开演".into(),
            body: "private".into(),
        }
    }
    #[test]
    fn only_future_unique_confirmed_items_with_privacy_and_quiet_hours() {
        use chrono::Timelike;
        let t = 1_800_000_000;
        let mut r = AlertRules {
            hide_body: true,
            ..Default::default()
        };
        let mut invalid = reminder(t + 1);
        invalid.expires = t;
        let mut rows = vec![
            reminder(t + 12),
            reminder(t + 12),
            invalid,
            reminder(t),
            reminder(t - 1),
        ];
        rows.push(Reminder {
            key: "x:123".into(),
            ..reminder(t + 100)
        });
        let planned = prepare(rows.clone(), &r, t, Language::English);
        assert_eq!(planned.len(), 1);
        assert_eq!(planned[0].at, t + 12);
        assert_eq!(planned[0].title, Language::English.reminder());
        assert!(!serde_json::to_string(&planned).unwrap().contains("private"));
        let h = chrono::DateTime::from_timestamp(t + 12, 0)
            .unwrap()
            .with_timezone(&chrono::Local)
            .hour() as u8;
        r.quiet = Some([h, (h + 1) % 24]);
        assert!(prepare(rows, &r, t, Language::Japanese).is_empty());
    }
    #[test]
    fn nearest_first_and_large_lists_leave_headroom() {
        let items = (1..=80).rev().map(reminder).collect();
        let planned = prepare(items, &AlertRules::default(), 0, Language::Japanese);
        assert_eq!(planned.len(), 48);
        assert_eq!(planned[0].at, 1);
        assert_eq!(planned[47].at, 48);
    }
}
