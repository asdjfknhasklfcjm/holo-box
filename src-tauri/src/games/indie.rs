use super::*;
use crate::locale::Language;
use chrono::NaiveDate;
use regex::Regex;
const BASE: &str = "https://ccmc-corp.com/holoIndie/";
pub(super) fn parse_page(html: &str) -> Result<(Vec<Event>, bool)> {
    let doc = Html::parse_document(html);
    let reg = Regex::new(r"^https://store\.steampowered\.com/app/(\d+)").unwrap();
    let dates = Regex::new(r"(\d{4})年(\d{1,2})月(\d{1,2})日").unwrap();
    let mut result = vec![];
    for a in doc.select(&sel("a[href*='steampowered.com/app/']")) {
        let Some(c) = reg.captures(a.attr("href").unwrap_or("")) else {
            continue;
        };
        let id = &c[1];
        let title = a.select(&sel("p")).next().map(txt).unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let cover = a
            .select(&sel("img"))
            .next()
            .and_then(|i| i.attr("src"))
            .filter(|s| s.starts_with("https://"))
            .unwrap_or_default();
        let day = a
            .select(&sel(".info p"))
            .next()
            .map(txt)
            .and_then(|d| {
                dates.captures(&d).and_then(|c| {
                    NaiveDate::from_ymd_opt(
                        c[1].parse().ok()?,
                        c[2].parse().ok()?,
                        c[3].parse().ok()?,
                    )
                })
            })
            .map(|d| d.to_string())
            .unwrap_or_default();
        let nodes = if day.is_empty() {
            vec![]
        } else {
            vec![Node {
                id: "release".into(),
                label: "发售".into(),
                when: day.clone(),
                kind: "start".into(),
            }]
        };
        result.push(Event {
            id: format!("game-indie-{id}"),
            game: "indie".into(),
            topic: "发售".into(),
            title,
            source: "CCMC".into(),
            date: day,
            url: format!("https://store.steampowered.com/app/{id}/"),
            cover: cover.into(),
            desc: "".into(),
            nodes,
            checked: 0,
            outfits: vec![],
        })
    }
    if result.is_empty() {
        return Err("目录格式变化".into());
    }
    Ok((
        result,
        doc.select(&sel("a.next, a[rel=next]")).next().is_some(),
    ))
}
pub(super) async fn catalog(client: &Client) -> Result<Vec<Event>> {
    let mut rows = BTreeMap::new();
    for page in 1..=60 {
        let url = if page == 1 {
            BASE.into()
        } else {
            format!("{BASE}page/{page}/")
        };
        let body = get(client, &url).await?;
        let (entries, more) = parse_page(&body)?;
        let before = rows.len();
        for e in entries {
            rows.insert(e.id.clone(), e);
        }
        if before == rows.len() {
            return Err("目录分页重复".into());
        }
        if !more && !body.contains(&format!("/holoIndie/page/{}/", page + 1)) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(850)).await;
    }
    if rows.len() < 60 {
        return Err("目录不完整，已保留上次快照".into());
    }
    Ok(rows.into_values().collect())
}
async fn api(client: &Client, url: String, due: bool) -> Option<Value> {
    if !due {
        return None;
    }
    serde_json::from_str(&get(client, &url).await.ok()?).ok()
}

fn steam_keys(id: u32, lang: Language) -> (String, String) {
    (
        format!("games-steam-{id}"),
        format!("games-steam-info-{id}-{}", lang.code()),
    )
}

fn due(value: &Value, t: i64, ttl: i64) -> bool {
    let attempt = value["attempt"].as_i64().unwrap_or(0);
    attempt <= 0 || attempt > t || t - attempt >= ttl
}

fn mentions_language(a: &Value, lang: Language) -> Option<bool> {
    let s = a["supported_languages"]
        .as_str()?
        .split("<br")
        .next()?
        .trim();
    if s.is_empty() {
        return None;
    }
    let names: &[&str] = match lang {
        Language::Simplified => &[
            "简体中文",
            "簡體中文",
            "Simplified Chinese",
            "中国語（簡体字）",
        ],
        Language::Traditional => &[
            "繁体中文",
            "繁體中文",
            "Traditional Chinese",
            "中国語（繁体字）",
        ],
        Language::English => &["英语", "英文", "English", "英語"],
        Language::Japanese => &["日语", "日文", "Japanese", "日本語"],
    };
    Some(names.iter().any(|name| s.contains(name)))
}

fn combine(mut stats: Value, info: &Value, lang: Language) -> Value {
    // 0.7.x kept the Simplified description in the otherwise shared metrics.
    if !info["detail"].is_null() {
        stats["info"] = info["detail"].clone()
    } else if lang != Language::Simplified {
        if let Some(obj) = stats.as_object_mut() {
            obj.remove("info");
        }
    }
    stats
}

#[tauri::command]
pub async fn game_steam(
    app: State<'_, Arc<App>>,
    id: u32,
    cache_only: bool,
    language: Option<Language>,
) -> Result<Value> {
    let lang = language.unwrap_or_else(crate::locale::current);
    let (key, info_key) = steam_keys(id, lang);
    let (mut v, mut info): (Value, Value) = {
        let db = app.db()?;
        (config(&db, &key)?, config(&db, &info_key)?)
    };
    if !v.is_object() {
        v = json!({})
    }
    if !info.is_object() {
        info = json!({})
    }
    let t = now();
    let metrics = due(&v, t, 600);
    let local = due(&info, t, if info["detail"].is_null() { 600 } else { 21600 });
    if cache_only || (!metrics && !local) {
        return Ok(combine(v, &info, lang));
    }
    let l = lang.pick(["schinese", "tchinese", "english", "japanese"]);
    let c = crate::http_client().map_err(|_| "商店连接失败")?;
    let (summary,recent,online,details)=tokio::join!(
 api(&c,format!("https://api.steampowered.com/IUserReviewsService/GetAppReviews/v1/?appid={id}&languages%5B0%5D=all&num_per_page=1"),metrics),
 api(&c,format!("https://store.steampowered.com/appreviews/{id}?json=1&language=all&purchase_type=all&filter=recent&num_per_page=100"),metrics),
 api(&c,format!("https://api.steampowered.com/ISteamUserStats/GetNumberOfCurrentPlayers/v1/?appid={id}"),metrics),
 api(&c,format!("https://store.steampowered.com/api/appdetails?appids={id}&l={l}"),local)
 );
    let stamp = now();
    if metrics {
        v["attempt"] = json!(stamp)
    }
    if local {
        info["attempt"] = json!(stamp)
    }
    if let Some(x) = summary {
        let t = &x["response"]["query_summary"];
        if let (Some(total), Some(good)) =
            (t["total_reviews"].as_u64(), t["total_positive"].as_u64())
        {
            if total >= good {
                v["reviews"] = json!({"total":total,"good":good,"stamp":stamp})
            }
        }
    }
    if let Some(x) = recent {
        if let Some(a) = x["reviews"].as_array() {
            let rows: Vec<_> = a
                .iter()
                .filter(|r| {
                    r["timestamp_created"]
                        .as_i64()
                        .is_some_and(|t| t > stamp - 30 * 86400)
                        && r["voted_up"].is_boolean()
                })
                .collect();
            v["recent"] = json!({"total":rows.len(),"good":rows.iter().filter(|r|r["voted_up"]==true).count(),"stamp":stamp})
        }
    }
    if let Some(x) = online {
        if let Some(n) = x["response"]["player_count"].as_u64() {
            v["online"] = json!({"count":n,"stamp":stamp})
        }
    }
    if let Some(x) = details {
        let a = &x[id.to_string()]["data"];
        if a["type"] == "game" && a["steam_appid"] == id {
            info["detail"] = json!({"supported":mentions_language(a,lang),"name":a["name"], "description":a["short_description"],"dev":a["developers"],"date":a["release_date"]["date"],"soon":a["release_date"]["coming_soon"],"stamp":stamp});
        }
    }
    let db = app.db()?;
    if metrics {
        set_config(&db, &key, &v)?
    }
    if local {
        set_config(&db, &info_key, &info)?
    }
    Ok(combine(v, &info, lang))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steam_shares_metrics_but_never_returns_a_different_language() {
        let old = json!({"info":{"description":"中文"},"online":{"count":8},"attempt":400});
        let ja = json!({"detail":{"description":"日本語"}});
        assert_eq!(
            steam_keys(1, Language::English).0,
            steam_keys(1, Language::Japanese).0
        );
        assert_ne!(
            steam_keys(1, Language::English).1,
            steam_keys(1, Language::Japanese).1
        );
        assert_eq!(
            combine(old.clone(), &Value::Null, Language::Simplified),
            old
        );
        assert_eq!(
            combine(old.clone(), &Value::Null, Language::English)["info"],
            Value::Null
        );
        let out = combine(old.clone(), &ja, Language::Japanese);
        assert_eq!(out["online"]["count"], 8);
        assert_eq!(out["info"]["description"], "日本語");
        assert!(!due(&old, 999, 600));
        assert!(due(&old, 1000, 600));
        assert!(due(&old, 2, 600));
        let langs = json!({"supported_languages":"英文, 印尼語, 日文<strong>*</strong><br>具備完整音效支援的語言"});
        assert_eq!(
            mentions_language(&langs, Language::Traditional),
            Some(false)
        );
        assert_eq!(mentions_language(&langs, Language::Japanese), Some(true));
        assert_eq!(mentions_language(&Value::Null, Language::Japanese), None);
    }
    #[test]
    fn indie_dates() {
        let (g,_)=parse_page("<a href='https://store.steampowered.com/app/3984450/'><p>HoloStrike!</p><div class='info'><p>発売日：未定</p></div></a>").unwrap();
        assert!(g[0].nodes.is_empty());
        let (g,_)=parse_page("<a href='https://store.steampowered.com/app/2647230/'><p>ホロパレード</p><div class='info'><p>発売日：2023年12月1日</p></div></a>").unwrap();
        assert_eq!(g[0].nodes[0].when, "2023-12-01");
    }
}
