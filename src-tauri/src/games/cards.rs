use super::*;
const KEY: &str = "games_cards_v1";
fn base(lang: &str) -> &'static str {
    if lang == "jp" {
        "https://hololive-official-cardgame.com"
    } else {
        "https://en.hololive-official-cardgame.com"
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Update {
    last: i64,
    attempt: i64,
    error: String,
    rows: BTreeMap<String, Value>,
    errata: BTreeMap<String, String>,
    rules: String,
    #[serde(default)]
    shops: super::shops::ShopFeed,
}
type Updates = BTreeMap<String, Update>;
fn full(e: scraper::ElementRef) -> String {
    e.descendants()
        .filter_map(|n| match n.value() {
            scraper::Node::Text(t) => Some(t.to_string()),
            scraper::Node::Element(el) => el.attr("alt").map(str::to_owned),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn page(lang: &str, body: &str) -> Result<Vec<Value>> {
    let doc = Html::parse_document(body);
    let mut out = vec![];
    for a in doc.select(&sel("a[href*='?id=']")) {
        let Some(no) = a.select(&sel("p.number")).next().map(txt) else {
            continue;
        };
        let Some(num) = a
            .attr("href")
            .and_then(|v| v.split("?id=").nth(1))
            .map(|v| v.split('&').next().unwrap_or(""))
        else {
            continue;
        };
        if num.is_empty() || !num.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Some(img) = a
            .select(&sel(".img img"))
            .next()
            .and_then(|e| e.attr("src"))
            .filter(|p| p.starts_with("/wp-content/"))
        else {
            continue;
        };
        let name = a.select(&sel("p.name")).next().map(txt).unwrap_or_default();
        let mut v = json!({"id":format!("{lang}{num}"),"no":no,"name":name,"img":img,"set":"","type":"","color":"","lines":[]});
        let mut lines = vec![];
        for dt in a.select(&sel("dt")) {
            let Some(dd) = dt.next_sibling_element() else {
                continue;
            };
            let value = full(dd);
            let key = match txt(dt).as_str() {
                "カードタイプ" | "Card Type" => "type",
                "タグ" | "Tag" => "tag",
                "レアリティ" | "Rarity" => "rare",
                "収録商品" | "Card Set" => "set",
                "色" | "Color" => "color",
                "HP" => "hp",
                "LIFE" | "Life" => "life",
                "バトンタッチ" | "Baton Pass" => "pass",
                "Bloomレベル" | "Bloom Level" => "level",
                "能力テキスト" | "Ability Text" | "Ability" | "Card Text" => {
                    lines.push(value);
                    continue;
                }
                _ => continue,
            };
            v[key] = json!(value);
        }
        for d in a.select(&sel(".txt > div:not(.info):not(.txtarea-Btn)")) {
            let line = d
                .select(&sel("p"))
                .map(full)
                .collect::<Vec<_>>()
                .join(" · ");
            if !line.is_empty() {
                lines.push(line)
            }
        }
        v["lines"] = json!(lines);
        out.push(v);
    }
    if out.is_empty() {
        return Err("官方卡表格式发生变化".into());
    }
    Ok(out)
}
async fn scan(lang: &str, u: &mut Update, c: &Client) -> Result<()> {
    let mut batch = vec![];
    for i in 1..=25 {
        let path = if i == 1 {
            "cardsearch/?view=text".into()
        } else {
            format!("cardsearch_ex?view=text&page={i}")
        };
        let rows = page(
            lang,
            &get(c, &format!("{}/cardlist/{path}", base(lang))).await?,
        )?;
        let found = rows
            .iter()
            .any(|r| u.rows.contains_key(r["id"].as_str().unwrap()));
        let end = rows.len() < 15;
        batch.extend(rows);
        if found
            || end
            || (i >= 2
                && batch
                    .iter()
                    .rev()
                    .take(15)
                    .all(|r| super::offline::bundled(r["id"].as_str().unwrap())))
        {
            break;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    }
    for r in batch {
        let id = r["id"].as_str().unwrap().to_owned();
        if u.rows.get(&id).is_some_and(|old| {
            old["zh"].is_array()
                && old["lines"] == r["lines"]
                && old["name"] == r["name"]
                && old["set"] == r["set"]
        }) {
            continue;
        }
        u.rows.insert(id, r);
    }
    if lang == "jp" {
        let body = get(c, &format!("{}/rules/errata/", base(lang))).await?;
        let docs = Html::parse_document(&body);
        for a in docs.select(&sel("a[href*='/errata/']")) {
            if let (Some(container), Some(url)) = (
                a.parent_element().and_then(|n| n.parent_element()),
                a.attr("href")
                    .filter(|s| s.starts_with("https://hololive-official-cardgame.com/errata/")),
            ) {
                for code in txt(container)
                    .split_whitespace()
                    .filter(|t| t.starts_with('h') && t.contains('-') && t.len() < 18)
                {
                    u.errata.insert(code.to_string(), url.to_string());
                }
            }
        }
    }
    Ok(())
}
pub(crate) async fn run(app: &App, c: &Client) {
    loop {
        #[cfg(mobile)]
        app.budget.wait(crate::phone_usage::Task::Cards).await;
        let mut data: Updates = app.db().and_then(|db| config(&db, KEY)).unwrap_or_default();
        for lang in ["jp", "en"] {
            #[cfg(mobile)]
            app.budget.wait(crate::phone_usage::Task::Cards).await;
            let u = data.entry(lang.into()).or_default();
            if now() - u.attempt < if u.error.is_empty() { 86400 } else { 3600 } {
                continue;
            }
            u.attempt = now();
            match scan(lang, u, c).await {
                Ok(()) => {
                    u.last = now();
                    u.error.clear();
                    if let Err(err) = super::offline::translate(&app.data_dir, &mut u.rows).await {
                        u.error = err;
                    }
                }
                Err(e) => u.error = e,
            }
            let _ = app.db().and_then(|db| set_config(&db, KEY, &data));
        }
        let shops = &mut data.entry("jp".into()).or_default().shops;
        let previous = shops.attempt;
        shops.refresh(c).await;
        // Also persist another failure with the same reason. Otherwise a restart
        // forgets the cooldown and sends us right back to the same report.
        if shops.attempt != previous {
            let _ = app.db().and_then(|db| set_config(&db, KEY, &data));
        }
        tokio::time::sleep(Duration::from_secs(1800)).await;
    }
}
#[cfg(desktop)]
pub(crate) async fn api(axum::extract::State(s): axum::extract::State<Service>) -> Output<Value> {
    success(config(&*s.app.db().map_err(rejected)?, KEY))
}
#[tauri::command]
pub async fn game_cards(app: State<'_, Arc<App>>) -> Result<Value> {
    if let Some(service) = &app.collector {
        if let Ok(data) = service.get::<Value>("games/cards").await {
            if !data.is_null() {
                set_config(&*app.db()?, KEY, &data)?;
                return Ok(data);
            }
        }
    }
    config(&*app.db()?, KEY)
}
#[tauri::command]
pub async fn game_card_detail(app: State<'_, Arc<App>>, id: String) -> Result<Value> {
    let lang = id.get(..2).ok_or("卡片编号无效")?;
    if !matches!(lang, "jp" | "en") || id.len() > 11 || id[2..].parse::<u32>().is_err() {
        return Err("卡片编号无效".into());
    }
    let k = format!("game-print-{id}");
    let cached: Value = config(&*app.db()?, &k)?;
    if cached["at"].as_i64().is_some_and(|t| now() - t < 86400 * 7) {
        return Ok(cached);
    }
    let url = format!("{}/cardlist/?id={}", base(lang), &id[2..]);
    let body = match get(&crate::http_client().map_err(|_| "连接失败")?, &url).await {
        Ok(b) => b,
        Err(_) if !cached.is_null() => return Ok(cached),
        Err(e) => return Err(e),
    };
    let doc = Html::parse_document(&body);
    let artist = doc
        .select(&sel(".ill-name span"))
        .next()
        .map(txt)
        .unwrap_or_default();
    let qa: Vec<_> = doc.select(&sel(".qa-List_Item")).map(|e| txt(e)).collect();
    let v = json!({"at":now(),"artist":artist,"qa":qa});
    set_config(&*app.db()?, &k, &v)?;
    Ok(v)
}
