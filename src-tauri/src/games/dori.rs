//! Cache only the playable fields of public costume cards. Owned cards stay local.
use super::*;
use std::collections::BTreeSet;
const INDEX: &str = "https://wiki.xygg.de/zh/g/hololive";
const PREFIX: &str = "/zh/g/hololive/c/1/";
const BUNDLED: &str = include_str!("../../../src/games/outfits.json");

#[derive(Default, Serialize, Deserialize, Clone)]
#[serde(default)]
pub(super) struct Wardrobe {
    last: i64,
    attempt: i64,
    error: String,
    cards: BTreeMap<String, Value>,
    tried: BTreeMap<String, i64>,
}
fn known() -> &'static BTreeSet<String> {
    static IDS: std::sync::OnceLock<BTreeSet<String>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| {
        serde_json::from_str::<Vec<Value>>(BUNDLED)
            .expect("Dori outfits")
            .iter()
            .filter_map(|c| c["id"].as_str().map(str::to_owned))
            .collect()
    })
}
fn valid_id(s: &str) -> bool {
    s.starts_with("card-")
        && (12..=60).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}
fn index(html: &str) -> Result<Vec<String>> {
    let doc = Html::parse_document(html);
    let ids: Vec<String> = doc
        .select(&sel("a.card-title"))
        .filter_map(|a| a.attr("href")?.strip_prefix(PREFIX))
        .filter(|s| valid_id(s))
        .map(str::to_string)
        .collect();
    if ids.is_empty() {
        return Err("角色图鉴列表暂不可读".into());
    }
    Ok(ids)
}
fn lines(t: &str) -> Vec<String> {
    t.lines()
        .map(|v| {
            let s = v.trim();
            let s = if s.starts_with("Lv.") {
                s.split_once(':').map_or(s, |x| x.1)
            } else {
                s
            };
            s.split_whitespace()
                .collect::<String>()
                .replace("纯洁", "清纯")
                .replace("品位", "感性")
                .replace("表现力", "表演")
                .replace("全体成员中", "全员")
                .replace("范围内的Holo成员面板效果提升", "范围内面板效果+")
                .replace("提升", " +")
                .replace("角色时", "角色时，")
                .replace("。在", "，在")
                .replace("，，", "，")
                .replace("所有参数", "全属性")
                .replace("时全员", "时，全员")
                .replace("时2名", "时，2名")
                .replace("时得分", "时，得分")
                .replace("时每", "时，每")
                .replace("%队内", "%。队内")
                .replace("%达成", "%，达成")
                .replace("%技能", "%，技能")
                .replace("%全员", "%。全员")
                .replace("%且", "%，且")
                .trim_end_matches("。")
                .replace("队伍中有至少", "队内至少")
                .replace("%队内", "%。队内")
        })
        .filter(|v| !v.is_empty() && v.len() < 1100)
        .collect()
}
fn extract(id: &str, html: &str) -> Result<Value> {
    let doc = Html::parse_document(html);
    let get = |q: &str| doc.select(&sel(q)).next().map(txt).unwrap_or_default();
    let mut kv = BTreeMap::new();
    for th in doc.select(&sel(".kv-table th")) {
        if let Some(td) = th.next_siblings().find_map(scraper::ElementRef::wrap) {
            let text = txt(th);
            let k = text.split_whitespace().next().unwrap_or_default();
            kv.insert(k.to_owned(), txt(td));
        }
    }
    let field = |key: &str| kv.get(key).cloned().unwrap_or_default();
    let stat = |k: &str| {
        field(k)
            .rsplit('→')
            .next()
            .unwrap_or_default()
            .trim()
            .replace(',', "")
            .parse::<i32>()
            .unwrap_or_default()
    };
    let mut skills = BTreeMap::new();
    for el in doc.select(&sel("[data-text-pane=zh] .card-text-block")) {
        if let Some(prev) = el.prev_siblings().find_map(scraper::ElementRef::wrap) {
            let slot = match txt(prev).as_str() {
                "主动技能" => "active",
                "被动技能" => "passive",
                "特殊技能" => "special",
                "队长技能（专属服装）" => "leader",
                "技能树连携效果" => "connect",
                _ => continue,
            };
            skills.insert(slot, lines(&el.text().collect::<String>()));
        }
    }
    let name = |q: &str| {
        get(q)
            .trim_start_matches('『')
            .split('』')
            .next()
            .unwrap_or_default()
            .to_string()
    };
    let label = get(".name-panes [data-text-pane=ja]");
    let (jp, member) = label
        .trim_start_matches('『')
        .split_once('』')
        .ok_or("缺少衣装名")?;
    // December's localized pill captions reverse Cute and Happy. Use the
    // type id, checked against the JA card catalog and JA skill conditions.
    let attribute = doc
        .select(&sel(
            ".kv-table .pill-attr-1, .kv-table .pill-attr-2, .kv-table .pill-attr-3",
        ))
        .next()
        .and_then(|tag| {
            tag.value().classes().find_map(|name| match name {
                "pill-attr-1" => Some("可爱"),
                "pill-attr-2" => Some("清纯"),
                "pill-attr-3" => Some("快乐"),
                _ => None,
            })
        })
        .ok_or("未知角色属性")?;
    let english = get(".name-panes [data-text-pane=en]");
    let (en, roman) = english.trim_start_matches('『').split_once('』').unwrap_or_default();
    let title = name(".name-panes [data-text-pane=zh]");
    let date = field("实装日");
    let rank = id
        .split('-')
        .nth(2)
        .and_then(|x| x.parse::<u8>().ok())
        .unwrap_or_default();
    let src = doc
        .select(&sel("img.art-img"))
        .next()
        .and_then(|a| a.attr("src"))
        .unwrap_or_default();
    if !valid_id(id)
        || !src.contains(&format!("/{id}"))
        || title.is_empty()
        || jp.is_empty()
        || member.is_empty()
        || field("属性").is_empty()
        || field("成员").is_empty()
        || chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err()
        || !(3..=5).contains(&rank)
        || !skills.get("active").is_some_and(|v| !v.is_empty())
        || (rank == 5
            && !["active", "passive", "leader", "special", "connect"]
                .iter()
                .all(|key| skills.get(key).is_some_and(|v| !v.is_empty())))
    {
        return Err("角色卡资料不完整".into());
    }
    Ok(
        json!({"id":id,"title":title,"jp":jp,"en":en.trim(),"roman":roman.trim(),"name":field("成员"),"member":member,
        "group":field("期生"),"attribute":attribute,"date":date,"rank":rank,
        "stats":[stat("表演"),stat("技巧"),stat("感性")],"outfit":field("专属服装"),
        "skills":skills}),
    )
}

impl Wardrobe {
    pub(super) async fn update(&mut self, client: &Client, force: bool) -> bool {
        let interval = if force {
            60
        } else if self.error.is_empty() {
            21600
        } else {
            1800
        };
        if now() - self.attempt < interval {
            return false;
        }
        self.attempt = now();
        match self.scan(client).await {
            Ok(()) => {
                self.last = now();
                self.error.clear();
            }
            Err(e) => self.error = e,
        }
        true
    }
    async fn scan(&mut self, client: &Client) -> Result<()> {
        let mut queue = vec![];
        for page in 1..=5 {
            let url = if page == 1 {
                INDEX.into()
            } else {
                format!("{INDEX}?page={page}")
            };
            let rows = index(&get(client, &url).await?)?;
            let end = rows.len() < 50 || rows.iter().any(|id| known().contains(id));
            for id in rows {
                if !known().contains(&id) && !self.cards.contains_key(&id) && !queue.contains(&id) {
                    queue.push(id)
                }
            }
            if end {
                break;
            }
        }
        queue.sort_by_key(|id| self.tried.get(id).copied().unwrap_or_default());
        let mut pending = queue.len();
        for id in queue.into_iter().take(6) {
            self.tried.insert(id.clone(), now());
            tokio::time::sleep(Duration::from_millis(1250)).await;
            let body = get(client, &format!("{INDEX}/c/1/{id}")).await?;
            if let Ok(card) = extract(&id, &body) {
                self.tried.remove(&id);
                self.cards.insert(id, card);
                pending -= 1;
            }
        }
        if pending > 0 {
            return Err(format!("还有 {pending} 张新卡待补全，稍后重试"));
        }
        Ok(())
    }
}

// Associate only an explicit outfit title, never merely the publish day or the talent.
pub(super) fn outfits(article: &str) -> Vec<String> {
    let doc = Html::parse_document(article);
    let re =
        regex::Regex::new(r"[★☆]\s*[３４５345]\s*[［【\[「『]([^］】\]」』\n]{1,90})[］】\]」』]")
            .unwrap();
    let mut keys = vec![];
    for p in doc.select(&sel(".gdb-article,.NewsDetail__body")) {
        for m in re.captures_iter(&txt(p)) {
            let name = m[1].trim().to_owned();
            if !name.is_empty() && !keys.contains(&name) && keys.len() < 24 {
                keys.push(name)
            }
        }
    }
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    #[ignore = "reads two public outfit profiles without changing the wardrobe"]
    async fn live_outfit_profiles() {
        let client = crate::http_client().unwrap();
        let ids=index(&get(&client,INDEX).await.unwrap()).unwrap();
        assert!(ids.len()>=2);
        for id in ids.iter().take(2) {
            tokio::time::sleep(Duration::from_millis(1200)).await;
            let html=get(&client,&format!("{INDEX}/c/1/{id}")).await.unwrap();
            let row=extract(id,&html).unwrap();
            assert!(row["stats"][0].as_i64().unwrap() > 0);
            assert!(!row["group"].as_str().unwrap().is_empty());
        }
    }
    #[test]
    fn only_explicit_cards() {
        assert!(index("<a class=card-title href='https://elsewhere'>bad</a>").is_err());
        assert!(extract("card-00001-5-uniq-0001-00", "<html>no data</html>").is_err());
        let t = "<div class=gdb-article>★5［A］雪花ラミィ ★5[B] ★5【A】 新★5メンバー</div>";
        assert_eq!(outfits(t), ["A", "B"]);
    }
    #[test]
    #[ignore = "verified public card snapshots in HOLO_DORI_FIXTURES"]
    fn recorded_cards() {
        let root = std::path::PathBuf::from(std::env::var("HOLO_DORI_FIXTURES").unwrap());
        let read = |file: &str| std::fs::read_to_string(root.join(file)).unwrap();
        let mut cards = vec![];
        let mut missing = vec![];
        for page in ["xycn", "xycn2", "xycn3", "xycn4", "xycn5"] {
            for id in index(&read(page)).unwrap() {
                let path = root.join("outfits").join(&id);
                if !path.exists() {
                    missing.push(id);
                    continue;
                }
                let row = extract(&id, &std::fs::read_to_string(path).unwrap())
                    .unwrap_or_else(|e| panic!("{id} {e}"));
                assert!(row["stats"][0].as_i64().unwrap() > 0, "{id}");
                assert!(!row["group"].as_str().unwrap().is_empty(), "{id}");
                cards.push(row);
            }
        }
        std::fs::write(
            root.join("parsed.json"),
            serde_json::to_string(&cards).unwrap(),
        )
        .unwrap();
        assert!(missing.is_empty(), "{} missing", missing.len());
        for (article, expected) in [
            ("66855", 2),
            ("66224", 4),
            ("65802", 5),
            ("65414", 3),
            ("65016", 5),
            ("64568", 4),
            ("64062", 3),
            ("62979", 3),
            ("62603", 4),
            ("61586", 2),
            ("61096", 5),
        ] {
            let found = outfits(&read(article));
            assert!(
                found.len() >= expected,
                "{article}: {} entries",
                found.len()
            );
        }
        assert_eq!(outfits(&read("67387")).len(), 4);
        assert_eq!(cards.len(), 219);
        let alt: BTreeMap<String, String> =
            serde_json::from_str(include_str!("../../../src/games/dori-art.json")).unwrap();
        let check = Html::parse_document(&read("labcards"));
        let attrs: BTreeMap<_, _> = check
            .select(&sel("article.member-card"))
            .filter_map(|node| {
                let img = node.select(&sel(".member-card-art img")).next()?;
                Some((
                    img.attr("src")?
                        .rsplit('/')
                        .next()?
                        .trim_end_matches(".webp"),
                    (
                        node.attr("data-attribute")?,
                        node.attr("data-rarity")?,
                        img.attr("alt")?.split(" — ").next()?,
                    ),
                ))
            })
            .collect();
        for c in &cards {
            let id = c["id"].as_str().unwrap();
            let (attr, rank, member) = attrs[alt[id].as_str()];
            let translated = match attr {
                "キュート" => "可爱",
                "ピュア" => "清纯",
                "ハッピー" => "快乐",
                _ => panic!("unknown"),
            };
            assert_eq!(c["attribute"], translated, "{id}");
            assert_eq!(c["rank"], rank.parse::<i32>().unwrap(), "{id}");
            assert_eq!(c["member"], member, "{id}");
        }
    }
}
