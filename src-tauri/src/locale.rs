//! Language is a device preference. The collector never changes other clients'
//! display language. Each translation request carries its own explicit target.
use crate::{
    workspace::{config, set_config},
    App,
};
use serde::{Deserialize, Serialize};
use std::sync::{
    atomic::{AtomicU8, Ordering},
    Arc,
};
#[cfg(any(target_os = "macos", target_os = "windows"))]
use tauri::Manager;
use tauri::State;

#[derive(Clone, Copy, Default, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[repr(u8)]
pub enum Language {
    #[default]
    #[serde(rename = "zh-CN")]
    Simplified,
    #[serde(rename = "zh-TW")]
    Traditional,
    #[serde(rename = "en")]
    English,
    #[serde(rename = "ja")]
    Japanese,
}
const ALL: [Language; 4] = [
    Language::Simplified,
    Language::Traditional,
    Language::English,
    Language::Japanese,
];
static CURRENT: AtomicU8 = AtomicU8::new(0);
pub fn current() -> Language {
    ALL[CURRENT.load(Ordering::Acquire) as usize]
}

impl Language {
    pub fn code(self) -> &'static str {
        self.pick(["zh-CN", "zh-TW", "en", "ja"])
    }
    pub fn pick(self, choices: [&str; 4]) -> &str {
        choices[self as usize]
    }
    pub fn accepts(self, language: &str) -> bool {
        let code = language.trim().replace('_', "-").to_ascii_lowercase();
        match self {
            Self::Simplified => matches!(code.as_str(), "zh" | "zh-cn" | "zh-hans"),
            Self::Traditional => matches!(code.as_str(), "zh-tw" | "zh-hant" | "zh-hk"),
            _ => code.split('-').next() == Some(self.code()),
        }
    }
    pub fn message(self) -> &'static str {
        self.pick([
            "打开 Holo Box 查看消息",
            "開啟 Holo Box 查看訊息",
            "Open Holo Box to read the message",
            "Holo Box でお知らせを見る",
        ])
    }
    pub fn reminder(self) -> &'static str {
        self.pick(["企划提醒", "企劃提醒", "Event reminder", "イベント通知"])
    }
    pub fn label(self, key: &str) -> &str {
        let row = match key {
            "开播待机" => ["开播待机", "直播待機", "Upcoming stream", "配信予定"],
            "正在开播" => ["正在开播", "直播中", "Live now", "配信中"],
            "回放可用" => [
                "回放可用",
                "回放已上架",
                "Replay available",
                "アーカイブ公開",
            ],
            "新推文" => ["新推文", "新貼文", "New post", "新しいポスト"],
            "新视频" => ["新视频", "新影片", "New video", "新着動画"],
            "B 站动态" => ["B 站动态", "B 站動態", "Bilibili post", "ビリビリの投稿"],
            "开演" => ["开演", "開演", "Show starts", "開演"],
            "购票截止" => [
                "购票截止",
                "購票截止",
                "Ticket deadline",
                "チケット販売終了",
            ],
            "回放截止" => ["回放截止", "回放截止", "Replay ends", "アーカイブ公開終了"],
            "预售截止" => ["预售截止", "預購截止", "Preorders close", "予約締切"],
            "官方商店" => ["官方商店", "官方商店", "Official shop", "公式ショップ"],
            "开始" => ["开始", "開始", "Starts", "開始"],
            "截止" => ["截止", "截止", "Ends", "終了"],
            "活动" => ["活动", "活動", "Event", "イベント"],
            "招募" => ["招募", "招募", "Recruitment", "ガチャ"],
            "发售" => ["发售", "發售", "Release", "発売"],
            _ => {
                if self == Self::Simplified {
                    return key;
                }
                // Keep OS notifications consistent with the interface, including
                // event names. Do not turn remote text into a template.
                static CATALOG: std::sync::LazyLock<
                    std::collections::HashMap<String, Vec<String>>,
                > = std::sync::LazyLock::new(|| {
                    serde_json::from_str(include_str!("../../src/i18n/messages.json"))
                        .expect("bundled UI catalog")
                });
                let slot = match self {
                    Self::English => 0,
                    Self::Japanese => 1,
                    _ => 2,
                };
                return CATALOG
                    .get(key)
                    .and_then(|row| row.get(slot))
                    .map_or(key, String::as_str);
            }
        };
        self.pick(row)
    }
    pub fn notice(self, line: &str) -> String {
        let whole = self.label(line);
        if whole != line || self == Self::Simplified {
            return whole.to_string();
        }
        line.split(" · ")
            .map(|part| {
                if let Some(n) = part
                    .strip_prefix("时段 ")
                    .filter(|n| !n.is_empty() && n.bytes().all(|x| x.is_ascii_digit()))
                {
                    return self.label("时段 {0}").replace("{0}", n);
                }
                self.label(part).to_string()
            })
            .collect::<Vec<_>>()
            .join(" · ")
    }
    pub fn member(self, member: &crate::model::Member) -> &str {
        let name = match self {
            _ if member.group == "自订主播" => member.name.as_str(),
            Self::English => &member.roman,
            Self::Japanese => &member.japanese,
            Self::Traditional if member.name != member.japanese => self.label(&member.name),
            _ => &member.name,
        };
        if name.is_empty() {
            &member.name
        } else {
            name
        }
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct TrayLabels(pub Vec<(tauri::menu::MenuItem<tauri::Wry>, [&'static str; 4])>);
fn activate(language: Language) {
    CURRENT.store(language as u8, Ordering::Release);
    #[cfg(target_os = "macos")]
    crate::native::set_language(language as u8);
    #[cfg(target_os = "android")]
    if let Ok(gui) = crate::native::handle() {
        tauri::async_runtime::spawn(async move {
            let lang = current().code();
            let _ = tauri_plugin_holo_portable::call(
                gui, "windowLanguage", serde_json::json!({"language":lang})
            ).await;
        });
    }
}
pub fn init(app: &App) {
    activate(
        app.db()
            .and_then(|db| config(&db, "ui_locale"))
            .unwrap_or_default(),
    );
}

#[tauri::command]
pub fn set_language(
    app: State<'_, Arc<App>>,
    gui: tauri::AppHandle,
    language: Language,
) -> Result<(), String> {
    let previous = current();
    if previous == language {
        return Ok(());
    }
    update_labels(
        previous,
        language,
        |target| {
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            let _ = (&gui, target);
            #[cfg(any(target_os = "macos", target_os = "windows"))]
            if let Some(menu) = gui.try_state::<TrayLabels>() {
                for (item, choices) in &menu.0 {
                    item.set_text(target.pick(*choices))
                        .map_err(crate::workspace::error)?;
                }
            }
            Ok(())
        },
        || set_config(&*app.db()?, "ui_locale", &language),
    )?;
    activate(language);
    #[cfg(mobile)]
    crate::notification_plan::changed();
    Ok(())
}

// Menu operations run without holding the DB lock. Reapply the old labels
// even when the menu failed partway through the update.
fn update_labels(
    previous: Language,
    next: Language,
    mut render: impl FnMut(Language) -> Result<(), String>,
    save: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if let Err(error) = render(next).and_then(|_| save()) {
        let _ = render(previous);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn language_failed_menu_or_write_restores_previous_labels() {
        for mode in ["menu", "disk", "ok"] {
            let mut log = Vec::new();
            let mut saved = false;
            let result = update_labels(
                Language::Traditional,
                Language::Japanese,
                |target| {
                    log.push(target);
                    if mode == "menu" && target == Language::Japanese {
                        return Err("label".into());
                    }
                    Ok(())
                },
                || {
                    if mode == "disk" {
                        return Err("db".into());
                    }
                    saved = true;
                    Ok(())
                },
            );
            assert_eq!(result.is_ok(), mode == "ok");
            assert_eq!(saved, mode == "ok");
            assert_eq!(
                log.last(),
                Some(if saved {
                    &Language::Japanese
                } else {
                    &Language::Traditional
                })
            );
        }
    }
    #[test]
    fn native_notices_localize_fields_but_preserve_links_and_unrecognized_titles() {
        assert_eq!(
            Language::English.notice("时段 2 · 截止 · 10:00"),
            "Period 2 · Ends · 10:00"
        );
        assert_eq!(
            Language::Traditional.notice("时段 1 · 开始"),
            "時段 1 · 開始"
        );
        assert_eq!(
            Language::Japanese.notice("时段 3 · 官方商店"),
            "期間 3 · 公式ショップ"
        );
        let original = "时段 {9}$wow · https://example.org/?title=开始";
        assert_eq!(Language::English.notice(original), original);
        assert_ne!(
            Language::English.label("冬空下的白色呼吸"),
            "冬空下的白色呼吸"
        );
    }
    #[test]
    fn only_supported_translation_targets() {
        for lang in ALL {
            assert_eq!(
                serde_json::from_value::<Language>(serde_json::json!(lang.code())).unwrap(),
                lang
            );
            for other in ALL {
                assert_eq!(lang.accepts(other.code()), lang == other);
            }
        }
        assert!(Language::Traditional.accepts("zh_Hant"));
        assert!(!Language::Traditional.accepts("zh"));
        assert!(serde_json::from_str::<Language>(r#""fr""#).is_err());
    }
}
