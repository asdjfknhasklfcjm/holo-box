//! Only use observed ranks. Never infer field shares from the top eight.
use super::*;
use std::collections::BTreeSet;
const BASE: &str = "https://hocg-logs.holotune.jp";
#[derive(Debug)]
struct Listing {
    path: String,
    date: String,
    title: String,
    size: usize,
}
fn listings(html: &str) -> Vec<Listing> {
    let doc = Html::parse_document(html);
    doc.select(&sel("tbody tr"))
        .filter_map(|r| {
            let cells: Vec<_> = r.select(&sel("td")).map(txt).collect();
            let anchor = r.select(&sel("a[href^='/tournaments/']")).next()?;
            let path = anchor.attr("href")?;
            let id = path.strip_prefix("/tournaments/")?;
            let date = chrono::NaiveDate::parse_from_str(cells.first()?, "%Y/%m/%d").ok()?;
            if id.is_empty()
                || id.len() > 14
                || !id.bytes().all(|c| c.is_ascii_digit())
                || cells.len() != 6
                || cells[5] != "8"
                || cells[1].contains("セレクション")
            {
                return None;
            }
            let size = cells[4].parse().ok()?;
            if size < 8 || cells[2].is_empty() {
                return None;
            }
            Some(Listing {
                path: path.to_owned(),
                date: date.to_string(),
                title: cells[2].clone(),
                size,
            })
        })
        .collect()
}
fn results(html: &str) -> Option<(Vec<String>, String)> {
    let doc = Html::parse_document(html);
    let mut ranks = BTreeMap::new();
    let mut seen = BTreeSet::new();
    let mut winning = None;
    for r in doc.select(&sel("tbody tr")) {
        let rank = txt(r.select(&sel("td")).next()?)
            .strip_suffix('位')?
            .parse::<usize>()
            .ok()?;
        if !(1..=8).contains(&rank) {
            continue;
        }
        let name = txt(r.select(&sel("a[href^='/oshi/']")).next()?);
        let player = r.select(&sel("a[href^='/player/']")).next()?.attr("href")?;
        if name.is_empty() || !seen.insert(player) || ranks.insert(rank, name).is_some() {
            return None;
        }
        if rank == 1 {
            let path = r.select(&sel("a[href^='/decks/']")).next()?.attr("href")?;
            let code = path.strip_prefix("/decks/")?;
            if !(2..=16).contains(&code.len()) || !code.bytes().all(|c| c.is_ascii_alphanumeric()) {
                return None;
            }
            winning = Some(path.to_string());
        }
    }
    (ranks.len() == 8).then_some((ranks.into_values().collect(), winning?))
}
fn report(item: &Listing, top: Vec<String>, path: &str, html: &str) -> Option<Value> {
    let doc = Html::parse_document(html);
    let link = doc
        .select(&sel("a[href^='/tournaments/']"))
        .find(|a| a.attr("href") == Some(&item.path))?;
    if !txt(link).contains("ブルームカップ") {
        return None;
    }
    let mut cards = BTreeMap::new();
    for a in doc.select(&sel("a[href^='/cards/'][title]")) {
        let no = a.attr("href")?.strip_prefix("/cards/")?;
        let qty = a.attr("title")?.rsplit_once(" x")?.1.parse::<u16>().ok()?;
        if no.len() > 20 || !no.starts_with('h') || !(1..=50).contains(&qty) {
            return None;
        }
        // Multiple prints of one card may share a number in the deck log.
        let total = cards.entry(no).or_insert(0u16);
        *total = total.checked_add(qty)?;
    }
    if cards.values().map(|n| *n as usize).sum::<usize>() != 71 {
        return None;
    }
    Some(
        json!({"id":format!("shop-{}",item.path.rsplit('/').next()?),"title":item.title,"date":item.date,"size":item.size,"top":top,"cards":cards,"url":format!("{BASE}{}",item.path),"deck":format!("{BASE}{path}")}),
    )
}
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub(super) struct ShopFeed {
    pub rows: Vec<Value>,
    pub last: i64,
    pub(super) attempt: i64,
    tried: BTreeMap<String, i64>,
    pub error: String,
}
impl ShopFeed {
    // Several incomplete reports can occupy the first page indefinitely.
    // Stay within the same per-batch limit but give unseen results a turn.
    fn pending(&mut self, list: Vec<Listing>) -> Vec<Listing> {
        let mut queued = BTreeSet::new();
        let saved: BTreeSet<_> = self
            .rows
            .iter()
            .filter_map(|r| r["url"].as_str()?.strip_prefix(BASE))
            .collect();
        let mut remaining: Vec<_> = list
            .into_iter()
            .filter(|i| {
                i.title.len() < 320
                    && !saved.contains(i.path.as_str())
                    && queued.insert(i.path.clone())
            })
            .collect();
        self.tried.retain(|url, _| queued.contains(url));
        remaining.sort_by_key(|i| self.tried.get(&i.path).copied().unwrap_or_default());
        remaining.truncate(5);
        remaining
    }
    async fn collect(&mut self, c: &Client) -> Result<()> {
        let list = listings(&get(c, &format!("{BASE}/tournaments")).await?);
        if list.is_empty() {
            return Err("暂时没有可核实的八强记录".into());
        }
        let mut touched = 0;
        let mut failed = 0;
        for item in self.pending(list) {
            self.tried.insert(item.path.clone(), now());
            touched += 1;
            tokio::time::sleep(Duration::from_millis(1100)).await;
            let ranks = get(c, &format!("{BASE}{}", item.path)).await?;
            let Some((top, deck)) = results(&ranks) else {
                failed += 1;
                continue;
            };
            tokio::time::sleep(Duration::from_millis(1100)).await;
            let html = get(c, &format!("{BASE}{deck}")).await?;
            if let Some(row) = report(&item, top, &deck, &html) {
                self.tried.remove(&item.path);
                self.rows.push(row);
            } else {
                failed += 1
            }
        }
        self.rows
            .sort_by(|a, b| b["date"].as_str().cmp(&a["date"].as_str()));
        self.rows.truncate(180);
        if touched > 0 && failed == touched {
            return Err("本轮无可核验的店赛牌表".into());
        }
        Ok(())
    }
    pub async fn refresh(&mut self, c: &Client) {
        if now() - self.attempt < if self.error.is_empty() { 86400 } else { 21600 } {
            return;
        }
        self.attempt = now();
        match self.collect(c).await {
            Ok(()) => {
                self.last = now();
                self.error.clear()
            }
            Err(e) => self.error = e,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn incomplete_reports_never_monopolize_the_five_checks() {
        let list = || {
            (0..8)
                .map(|i| Listing {
                    path: format!("/tournaments/{i}"),
                    date: "2026-12-18".into(),
                    title: "t".into(),
                    size: 16,
                })
                .collect::<Vec<_>>()
        };
        let mut feed = ShopFeed::default();
        feed.rows
            .push(json!({"url":format!("{BASE}/tournaments/0")}));
        let mut duplicated = list();
        duplicated.extend(list());
        let first = feed.pending(duplicated);
        assert_eq!(first.len(), 5);
        for item in first {
            feed.tried.insert(item.path, 10);
        }
        let mut feed: ShopFeed =
            serde_json::from_str(&serde_json::to_string(&feed).unwrap()).unwrap();
        let later = feed.pending(list());
        assert_eq!(later.len(), 5);
        assert_eq!(later[0].path, "/tournaments/6");
        assert_eq!(later[1].path, "/tournaments/7");
        assert!(later.iter().all(|item| item.path != "/tournaments/0"));
    }
    #[tokio::test]
    #[ignore = "queries public Japanese shop reports without touching stored user preferences"]
    async fn live_store_reports() {
        let mut feed = ShopFeed::default();
        feed.collect(&crate::http_client().unwrap()).await.unwrap();
        assert!(!feed.rows.is_empty());
        for row in &feed.rows {
            assert_eq!(
                row["cards"]
                    .as_object()
                    .unwrap()
                    .values()
                    .filter_map(|v| v.as_u64())
                    .sum::<u64>(),
                71
            )
        }
        println!("{} verified lists", feed.rows.len());
    }
    #[test]
    fn missing_ranks_are_not_invented() {
        assert!(results("<table><tbody><tr><td>1位</td></tr></tbody></table>").is_none());
        assert!(listings(
            "<table><tbody><tr><th><a href='/tournaments/1'>A</a></th></tr></tbody></table>"
        )
        .is_empty());
    }
    #[test]
    #[ignore = "requires public competition result snapshots"]
    fn recorded() {
        let root = std::path::PathBuf::from(std::env::var("HOLO_GAME_FIXTURES").unwrap());
        let read = |name: &str| std::fs::read_to_string(root.join(format!("log{name}"))).unwrap();
        let mut rows = vec![];
        for item in listings(&read("tournaments")) {
            let slug = item.path.rsplit('/').next().unwrap();
            if !["1872848", "1852286", "1846168", "1864595", "1871817"].contains(&slug) {
                continue;
            }
            let (top, deck) = results(&read(slug)).expect(slug);
            let html = read(deck.rsplit('/').next().unwrap());
            let fake = Listing {
                path: "/tournaments/0".into(),
                title: String::new(),
                size: 8,
                date: item.date.clone(),
            };
            assert!(report(&fake, top.clone(), &deck, &html).is_none());
            rows.push(report(&item, top, &deck, &html).expect(slug));
        }
        assert_eq!(rows.len(), 5);
        std::fs::write(
            root.join("shops.json"),
            serde_json::to_vec_pretty(&rows).unwrap(),
        )
        .unwrap();
    }
}
