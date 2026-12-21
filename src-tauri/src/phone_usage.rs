//! Suspend new batches in the background. On metered networks, optional
//! catalogs wait for the page that uses them. No network names, locations,
//! addresses or identifiers are requested.
use serde::Deserialize;
use tokio::sync::watch;

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    #[default]
    Auto,
    Always,
    Off,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Task {
    Core,
    Games,
    Cards,
    Art,
    Fan,
    Shop,
    Video,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Usage {
    active: bool,
    metered: bool,
    configured: bool,
    mode: Mode,
    sections: Vec<Task>,
}
impl Usage {
    fn permits(&self, task: Task) -> bool {
        let all = matches!(self.mode, Mode::Off) || self.mode == Mode::Auto && !self.metered;
        self.active
            && (task == Task::Core || (self.configured && (all || self.sections.contains(&task))))
    }
}
pub struct Budget(watch::Sender<Usage>);

impl Default for Budget {
    fn default() -> Self {
        // Protect the cold-start burst until the device reports its network.
        Self(
            watch::channel(Usage {
                metered: true,
                ..Default::default()
            })
            .0,
        )
    }
}

impl Budget {
    fn state(&self, active: bool, metered: bool) {
        self.0.send_if_modified(|u| {
            if u.active == active && u.metered == metered {
                return false;
            }
            u.active = active;
            u.metered = metered;
            true
        });
    }
    fn use_pages(&self, mode: Mode, sections: Vec<Task>) {
        self.0.send_if_modified(|u| {
            if u.configured && u.mode == mode && u.sections == sections {
                return false;
            }
            u.configured = true;
            u.mode = mode;
            u.sections = sections;
            true
        });
    }
    pub fn allowed(&self, task: Task) -> bool {
        self.0.borrow().permits(task)
    }
    pub async fn wait(&self, task: Task) {
        if !self.allowed(task) {
            let mut watcher = self.0.subscribe();
            let _ = watcher.wait_for(|u| u.permits(task)).await;
        }
    }
}

#[cfg(mobile)]
#[tauri::command]
pub fn mobile_activity(
    app: tauri::State<'_, std::sync::Arc<crate::App>>,
    mode: Mode,
    sections: Vec<Task>,
) {
    app.budget.use_pages(mode, sections);
}

#[cfg(mobile)]
pub async fn monitor(app: std::sync::Arc<crate::App>, gui: tauri::AppHandle) {
    let mut initial = true;
    loop {
        let change = tauri_plugin_holo_portable::call(&gui, "takeBudget", serde_json::json!({}));
        // The first reply must arrive even if a connection monitor is
        // unavailable. Subsequent requests block until a real change.
        let res = if initial {
            tokio::time::timeout(std::time::Duration::from_secs(5), change)
                .await
                .unwrap_or_else(|_| Err("monitor unavailable".into()))
        } else {
            change.await
        };
        match res {
            Ok(v) if v["active"].is_boolean() => {
                let active = v["active"] == true;
                let was = app.budget.allowed(Task::Core);
                app.budget.state(active, v["metered"] != false);
                if active && !was {
                    crate::notification_plan::changed()
                }
                initial = false;
            }
            _ => {
                // Retain primary feeds even if the optional native monitor fails.
                if initial {
                    app.budget.state(true, true)
                }
                tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures_util::FutureExt;
    #[tokio::test]
    async fn expensive_links_defer_secondary_batches_and_resume_on_page_change() {
        let q = Budget::default();
        let all = [
            Task::Core,
            Task::Games,
            Task::Cards,
            Task::Art,
            Task::Fan,
            Task::Shop,
            Task::Video,
        ];
        assert!(all.iter().all(|&k| !q.allowed(k)));
        q.state(true, true);
        assert!(q.allowed(Task::Core));
        assert!(!q.allowed(Task::Games));
        let watch = q.wait(Task::Games);
        tokio::pin!(watch);
        assert!(watch.as_mut().now_or_never().is_none());
        q.use_pages(Mode::Auto, vec![Task::Art]);
        assert!(q.allowed(Task::Art));
        assert!(watch.as_mut().now_or_never().is_none());
        q.use_pages(Mode::Auto, vec![Task::Games]);
        assert!(watch.as_mut().now_or_never().is_some());
        q.state(true, false);
        assert!(all.iter().all(|&k| q.allowed(k)));
        q.use_pages(Mode::Always, vec![]);
        assert!(!q.allowed(Task::Shop));
        q.use_pages(Mode::Off, vec![]);
        assert!(q.allowed(Task::Fan));
        q.state(false, false);
        assert!(all.iter().all(|&k| !q.allowed(k)));
    }
}
