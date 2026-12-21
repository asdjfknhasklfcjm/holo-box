// Geek Jack's hololive landing page lists creator collections, not products.
// Read ordinary public HTML and spread the member scans over successive polls.
use super::*;

const BASE: &str = "https://shop.geekjack.net";
const INDEX: &str = "https://shop.geekjack.net/pages/hololive";
const PRODUCT: &str = "https://shop.geekjack.net/products/";

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Health {
    last_success: Option<i64>,
    error: Option<String>,
    listings: usize,
    next_poll: i64,
    next_index: i64,
    next_home: i64,
    next_detail: i64,
    detail_checks: BTreeMap<String, DetailCheck>,
    members: Vec<String>,
    cursor: usize,
    split_checked: bool,
}

fn member_slug(id: &str) -> &str {
    if id == "la-darknesss" {
        "laplus-darknesss"
    } else {
        id
    }
}
fn directory(html: &str, members: &[Member]) -> Result<Vec<String>> {
    let doc = Html::parse_document(html);
    let selector = Selector::parse("a.CollectionItem[href]").unwrap();
    let mut ids = vec![];
    for a in doc.select(&selector) {
        let Some(slug) = a
            .value()
            .attr("href")
            .and_then(|u| u.strip_prefix("/collections/"))
        else {
            continue;
        };
        if key_valid(slug)
            && members.iter().any(|m| member_slug(&m.id) == slug)
            && !ids.iter().any(|id| id == slug)
        {
            ids.push(slug.to_string());
        }
    }
    if ids.is_empty() {
        return Err("未识别到成员目录".into());
    }
    Ok(ids)
}

static CAMPAIGN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r#"(?i)^\[(\d{8})\s*[-–]\s*(\d{8})\]\s*(?:\[[^\]]+\]\s*)*["“]([^"”]+?)\s+(?:birthday\s+(20\d\d)|(\d{1,2}(?:st|nd|rd|th))\s+anniversary)["”]\s+"#
).unwrap()
});

#[derive(Debug)]
struct Listing {
    id: String,
    member: String,
    url: String,
    title: String,
    cover: String,
    end: When,
}
fn compact(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

fn cards(html: &str, members: &[Member], stamp: i64) -> Result<Vec<Listing>> {
    let doc = Html::parse_document(html);
    let card = Selector::parse(".ProductItem__Wrapper").unwrap();
    let name = Selector::parse(".ProductItem__Title a[href]").unwrap();
    let fallback = Selector::parse("noscript").unwrap();
    let sold = Selector::parse(".ProductItem__Label--soldOut").unwrap();
    let img =
        Selector::parse("img.ProductItem__Image:not(.ProductItem__Image--alternate)").unwrap();
    let today = local(stamp).date_naive();
    let mut recognized = false;
    let mut items = BTreeMap::new();
    for node in doc.select(&card) {
        let Some(a) = node.select(&name).next() else {
            continue;
        };
        let Some(handle) = a
            .value()
            .attr("href")
            .and_then(|h| h.strip_prefix("/products/"))
        else {
            continue;
        };
        let text = a
            .text()
            .flat_map(str::split_whitespace)
            .collect::<Vec<_>>()
            .join(" ");
        recognized |= text.starts_with('[');
        if node.select(&sold).next().is_some() || !key_valid(handle) || handle.contains("voice") {
            continue;
        }
        let Some(c) = CAMPAIGN.captures(&text) else {
            continue;
        };
        let (Ok(start), Ok(end)) = (
            NaiveDate::parse_from_str(&c[1], "%Y%m%d"),
            NaiveDate::parse_from_str(&c[2], "%Y%m%d"),
        ) else {
            continue;
        };
        if today < start || today > end || (end - start).num_days() > 180 {
            continue;
        }
        let owner = compact(&c[3]);
        let Some(m) = members.iter().find(|m| {
            !m.roman.is_empty()
                && (compact(&m.roman) == owner || compact(member_slug(&m.id)) == owner)
        }) else {
            continue;
        };
        if !handle.starts_with(&format!("{}-", member_slug(&m.id))) {
            continue;
        }
        let (suffix, title) = if let Some(year) = c.get(4) {
            (
                format!("birthday_{}", year.as_str()),
                format!("{} 生日纪念 {}", m.name, year.as_str()),
            )
        } else {
            (
                format!("anniversary_{}", c[5].to_ascii_lowercase()),
                format!(
                    "{} {} 周年纪念",
                    m.name,
                    c[5].trim_end_matches(|ch: char| ch.is_ascii_alphabetic())
                ),
            )
        };
        let slug = if m.id == "la-darknesss" {
            m.id.clone()
        } else {
            compact(&m.id)
        };
        let id = format!("shop_{slug}_{suffix}");
        let cover = node
            .select(&img)
            .next()
            .and_then(|v| v.value().attr("src"))
            .and_then(provider::image_url)
            .or_else(|| {
                let html = node.select(&fallback).next()?.text().collect::<String>();
                let doc = Html::parse_fragment(&html);
                let src = doc.select(&img).next()?.value().attr("src")?;
                provider::image_url(src)
            })
            .filter(|url| {
                url.starts_with("https://shop.geekjack.net/")
                    || url.starts_with("https://cdn.shopify.com/")
            })
            .unwrap_or_default();
        let item = Listing {
            id: id.clone(),
            member: m.id.clone(),
            url: format!("{PRODUCT}{handle}"),
            title,
            cover,
            end: When {
                day: end.to_string(),
                time: String::new(),
                offset: "+09:00".into(),
            },
        };
        // A bundle, its limited edition and individual physical goods share one card.
        let rank = if handle.ends_with("complete-set") {
            0
        } else if handle.contains("complete-set") {
            1
        } else {
            2
        };
        let slot = items.entry(id).or_insert((3, None));
        if rank < slot.0 {
            *slot = (rank, Some(item));
        }
    }
    if !recognized {
        return Err("未识别到商品列表".into());
    }
    Ok(items.into_values().filter_map(|(_, item)| item).collect())
}

static PERIOD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
    r"(?i)order period\s*:\s*[a-z]+ \d{1,2}, 20\d{2} to (\d{1,2}:\d\d), ([a-z]+ \d{1,2}, 20\d{2}) \(JST\)"
).unwrap()
});
fn detail_time(html: &str, day: &str) -> Option<String> {
    let doc = Html::parse_document(html);
    let text = doc
        .select(&Selector::parse("main").unwrap())
        .next()?
        .text()
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ");
    let c = PERIOD.captures(&text)?;
    let end = NaiveDate::parse_from_str(&c[2], "%B %e, %Y").ok()?;
    let time = chrono::NaiveTime::parse_from_str(&c[1], "%H:%M").ok()?;
    (end.to_string() == day).then(|| time.format("%H:%M").to_string())
}

pub(crate) fn product_link(url: &str) -> bool {
    url.strip_prefix(PRODUCT).is_some_and(key_valid)
}

// Only display a day when the store has not published a precise time.
// The following midnight is a visibility boundary, never a reminder time.
pub(super) fn expires(end: &When) -> Option<i64> {
    if !end.time.is_empty() {
        return end.timestamp();
    }
    let midnight = NaiveDate::parse_from_str(&end.day, "%Y-%m-%d")
        .ok()?
        .succ_opt()?
        .and_hms_opt(0, 0, 0)?;
    Some(jst().from_local_datetime(&midnight).single()?.timestamp())
}

fn merge(db: &Connection, item: Listing, stamp: i64) -> Result<()> {
    let mut p = if let Some(old) = get_project(db, &item.id)? {
        old
    } else {
        let mut p = new_item(&item.title, &item.url, &item.cover);
        p.id = item.id;
        p.category = if p.id.contains("_birthday_") {
            "生日周边"
        } else {
            "周年周边"
        }
        .into();
        p.section = "goods".into();
        p.organizer = "Geek Jack".into();
        p.talents = vec![item.member];
        p
    };
    if p.section != "goods" {
        return Ok(());
    }
    // Preserve a 0.4.3 in-stock cache when adding the first dated store.
    if p.official_url.starts_with(SHOP) && p.deadlines.is_empty() && p.status == "scheduled" {
        p.official_listed_until = p.listed_until;
    }
    set_sale(&mut p, item.end, &item.url);
    refresh_sale_status(&mut p, stamp);
    if product_link(&p.official_url) {
        p.official_url.clone_from(&item.url)
    }
    if p.cover.is_empty() {
        p.cover = item.cover
    }
    p.sources.retain(|url| !product_link(url));
    p.sources.push(item.url);
    update(db, p, stamp)
}

// The member rotation can take longer than a cooldown. Keep the last check
// until the sale ends so a repeated batch still gives other items a turn.
const DETAIL_COOLDOWN: i64 = 6 * 3600;
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct DetailCheck {
    day: String,
    checked_at: i64,
}

async fn check_detail<F: std::future::Future<Output = Result<String>>>(
    picked: &mut BTreeMap<String, Listing>,
    old: &[Project],
    stamp: i64,
    h: &mut Health,
    fetch: impl FnOnce(String) -> F,
) {
    if stamp < h.next_detail {
        return;
    }
    let today = local(stamp).date_naive().to_string();
    h.detail_checks
        .retain(|_, check| check.day >= today && check.checked_at <= stamp);

    // Key by campaign, not the URL of a single variant. A changed sale date
    // needs fresh verification even if the previous date is still cooling down.
    let candidate = picked
        .values_mut()
        .filter_map(|item| {
            if item.end.day < today
                || !item.end.time.is_empty()
                || old.iter().any(|p| {
                    p.id == item.id
                        && sale_deadline(p, true)
                            .is_some_and(|d| d.when.day == item.end.day && !d.when.time.is_empty())
                })
            {
                return None;
            }
            let last = h
                .detail_checks
                .get(&item.id)
                .filter(|check| check.day == item.end.day)
                .map(|check| check.checked_at);
            if last.is_some_and(|at| stamp.saturating_sub(at) < DETAIL_COOLDOWN) {
                return None;
            }
            Some((last, item))
        })
        .min_by(|(a, left), (b, right)| a.cmp(b).then_with(|| left.end.day.cmp(&right.end.day)));

    let Some((_, item)) = candidate else { return };
    h.detail_checks.insert(
        item.id.clone(),
        DetailCheck {
            day: item.end.day.clone(),
            checked_at: stamp,
        },
    );
    // One request at most, even on a timeout, missing time or site-wide 429.
    match fetch(item.url.clone()).await {
        Ok(body) => item.end.time = detail_time(&body, &item.end.day).unwrap_or_default(),
        Err(e) if e.contains("429") => h.next_detail = stamp + DETAIL_COOLDOWN,
        Err(_) => {}
    }
}

async fn scan(app: &App, client: &reqwest::Client, stamp: i64, h: &mut Health) -> Result<()> {
    // Use the closing-soon shelf as well as the member directory. No per-SKU fan-out.
    let home = h.next_home <= stamp;
    let mut urls = vec![];
    if home {
        urls.push(BASE.to_string())
    }
    let mut error = None;
    if stamp >= h.next_index {
        h.next_index = stamp + POLL as i64;
        match fetch_store(client, INDEX)
            .await
            .and_then(|body| directory(&body, &app.members))
        {
            Ok(mut ids) => {
                // Start with known sales, then keep the rotation stable across directory reorders.
                if h.members.is_empty() {
                    let known = projects(&*app.db()?)?;
                    let active = known
                        .iter()
                        .filter(|p| {
                            p.section == "goods"
                                && p.status == "scheduled"
                                && p.listed_until > stamp
                                && !p.deadlines.is_empty()
                        })
                        .flat_map(|p| p.talents.iter().map(|id| member_slug(id)))
                        .collect::<BTreeSet<_>>();
                    ids.sort_by_key(|slug| !active.contains(slug.as_str()));
                } else {
                    ids.sort_by_key(|slug| {
                        h.members
                            .iter()
                            .position(|id| id == slug)
                            .unwrap_or(usize::MAX)
                    });
                }
                h.members = ids;
                h.next_index = stamp + 6 * 3600;
            }
            Err(e) if e.contains("429") || h.members.is_empty() && !home => return Err(e),
            Err(e) => error = Some(e),
        }
    }
    // One rotation on upgrade: 0.4.3 discarded the second date (and
    // sometimes the URL), so check creators with verified official sales first.
    if !h.split_checked && !h.members.is_empty() {
        let rows = projects(&*app.db()?)?;
        let missing = rows
            .iter()
            .filter(|p| {
                p.section == "goods"
                    && p.status == "scheduled"
                    && p.listed_until > stamp
                    && sale_deadline(p, false).is_some()
                    && sale_deadline(p, true).is_none()
            })
            .flat_map(|p| p.talents.iter().map(|id| member_slug(id)))
            .collect::<BTreeSet<_>>();
        let pos = h.cursor % h.members.len();
        h.members.rotate_left(pos);
        h.members
            .sort_by_key(|slug| !missing.contains(slug.as_str()));
        h.cursor = 0;
        h.split_checked = true;
    }
    let mut picked = BTreeMap::new();
    for i in 0..h.members.len().min(3) {
        let slug = &h.members[(h.cursor + i) % h.members.len()];
        if key_valid(slug) {
            urls.push(format!("{BASE}/collections/{slug}"));
        }
    }
    for url in urls {
        if url != BASE {
            // Advance only for attempted pages, including the rate-limited page.
            h.cursor = (h.cursor + 1) % h.members.len();
        }
        tokio::time::sleep(Duration::from_secs(5)).await;
        match fetch_store(client, &url)
            .await
            .and_then(|body| cards(&body, &app.members, stamp))
        {
            Ok(items) => {
                if url == BASE {
                    h.next_home = stamp + 6 * 3600;
                }
                for item in items {
                    picked.insert(item.id.clone(), item);
                }
                h.last_success = Some(stamp);
            }
            Err(e) => {
                let limited = e.contains("429");
                error = Some(e);
                if limited {
                    break;
                }
            }
        }
    }
    if error.is_none() && stamp >= h.next_detail {
        let old = projects(&*app.db()?)?;
        check_detail(&mut picked, &old, stamp, h, |url| async move {
            tokio::time::sleep(Duration::from_secs(5)).await;
            fetch_store(client, &url).await
        })
        .await;
    }
    let mut db = app.db()?;
    let tx = db.transaction().map_err(err)?;
    for item in picked.into_values() {
        merge(&tx, item, stamp)?;
    }
    tx.commit().map_err(err)?;
    if let Some(reason) = error {
        return Err(reason);
    }
    Ok(())
}

pub(super) async fn sync(app: &App, client: &reqwest::Client, stamp: i64, h: &mut Health) {
    if !store_due(h.next_poll, h.error.is_some() || !h.split_checked, stamp) {
        return;
    }
    h.next_poll = stamp + POLL as i64;
    h.error = scan(app, client, stamp, h).await.err().map(|reason| {
        if h.last_success == Some(stamp) {
            "Geek Jack 部分更新，其余沿用缓存"
        } else if reason.contains("429") {
            "Geek Jack 请求受限，稍后重试"
        } else {
            "Geek Jack 部分来源待恢复"
        }
        .into()
    });
}
pub(super) fn count(h: &mut Health, active: &[&Project], stamp: i64) {
    h.listings = active
        .iter()
        .filter(|p| store_until(p, true) > stamp)
        .count();
}

#[cfg(test)]
mod tests {
    use super::*;
    fn members() -> Vec<Member> {
        decode(include_str!("../../members.json")).unwrap()
    }
    fn stamp() -> i64 {
        jst()
            .with_ymd_and_hms(2026, 12, 16, 2, 0, 0)
            .unwrap()
            .timestamp()
    }
    fn sample(handle: &str) -> String {
        format!(
            r#"<div class="ProductItem__Wrapper"><noscript><img class="ProductItem__Image" src="//shop.geekjack.net/cdn/shop/files/cover.jpg"></noscript><h2 class="ProductItem__Title"><a href="/products/{handle}">[20261207 - 20270112] [Made to order] "Ookami Mio 8th Anniversary" Merch Complete Set</a></h2></div>"#
        )
    }
    fn detail_batch() -> BTreeMap<String, Listing> {
        let mio = sample("ookami-mio-8th-anniversary-merch-complete-set");
        let ayame = mio
            .replace("ookami-mio-8th-anniversary", "nakiri-ayame-birthday-2026")
            .replace("Ookami Mio 8th Anniversary", "Nakiri Ayame Birthday 2026")
            .replace("20270112", "20270114");
        let rows = cards(&(mio + &ayame), &members(), stamp()).unwrap();
        assert_eq!(rows.len(), 2);
        rows.into_iter().map(|row| (row.id.clone(), row)).collect()
    }

    #[tokio::test]
    async fn date_only_first_product_does_not_starve_later_reminder() {
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let mut health = ShopHealth::default();
        let mut requests = vec![];
        for time in [stamp(), stamp() + POLL as i64] {
            let mut batch = detail_batch();
            check_detail(&mut batch,&projects(&db).unwrap(),time,&mut health.geek_jack,|url|{
                let text = if url.contains("nakiri-ayame") {
                    "<main>Order Period: December 7, 2026 to 18:00, January 14, 2027 (JST)</main>"
                } else { "<main>Date only</main>" };
                requests.push(url);
                std::future::ready(Ok(text.into()))
            }).await;
            for item in batch.into_values() {
                merge(&db, item, time).unwrap();
            }
            db.execute(
                "INSERT OR REPLACE INTO project_feed_health VALUES('shop',?1)",
                [encode(&health).unwrap()],
            )
            .unwrap();
            health = shop_health(&db).unwrap();
        }
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("ookami-mio"));
        assert!(
            requests[1].contains("nakiri-ayame"),
            "requests: {requests:?}"
        );
        let rows = projects(&db).unwrap();
        let follows = rows
            .iter()
            .map(|p| Follow {
                project_id: p.id.clone(),
                kinds: vec![Kind::Sale],
                ..Default::default()
            })
            .collect::<Vec<_>>();
        let deadline = jst()
            .with_ymd_and_hms(2027, 1, 14, 18, 0, 0)
            .unwrap()
            .timestamp();
        for time in [deadline - 3 * DAY, deadline - DAY, deadline - 1] {
            tick(&db, &rows, &follows, time).unwrap();
        }
        let alerts = alert_rows(&db).unwrap();
        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].project_id, "shop_nakiriayame_birthday_2026");
        assert_eq!(alerts[0].deadline, deadline);
        assert_eq!(alerts[0].at, deadline - DAY);
    }
    #[tokio::test]
    async fn rotation_survives_long_gaps_errors_and_store_backoff() {
        let mut health = Health::default();
        let mut batch = detail_batch();
        let mut calls = Vec::new();
        let start = stamp();
        for (elapsed, error) in [
            (0, "HTTP 429"),
            (1800, ""),
            (DETAIL_COOLDOWN, "timeout"),
            (2 * DETAIL_COOLDOWN, "timeout"),
        ] {
            check_detail(&mut batch, &[], start + elapsed, &mut health, |url| {
                calls.push(url);
                std::future::ready(Err(error.into()))
            })
            .await;
        }
        assert_eq!(calls.len(), 3);
        assert!(calls[0].contains("ookami-mio"));
        assert!(calls[1].contains("nakiri-ayame"));
        assert_eq!(calls[0], calls[2]);
    }

    #[tokio::test]
    async fn no_extra_requests_and_changed_deadline_is_rechecked() {
        let mut h = Health::default();
        let mut batch = detail_batch();
        let start = stamp();
        for time in [start, start + 1800] {
            check_detail(&mut batch, &[], time, &mut h, |_| {
                std::future::ready(Ok("<main>date only</main>".into()))
            })
            .await;
        }
        assert_eq!(h.detail_checks.len(), 2);
        let unexpected =
            |_| -> std::future::Ready<Result<String>> { panic!("unexpected detail request") };
        check_detail(&mut batch, &[], start + 3600, &mut h, unexpected).await;
        let id = "shop_ookamimio_anniversary_8th";
        batch.get_mut(id).unwrap().end.day = "2027-01-15".into();
        check_detail(&mut batch, &[], start + 3600, &mut h, |url| {
            assert!(url.contains("ookami-mio"));
            std::future::ready(Ok(
                "<main>Order Period: December 7, 2026 to 18:00, January 15, 2027 (JST)</main>"
                    .into(),
            ))
        })
        .await;
        assert_eq!(batch[id].end.time, "18:00");
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        merge(&db, batch.remove(id).unwrap(), start + 3600).unwrap();
        let mut fresh = detail_batch();
        fresh.retain(|key, _| key == id);
        fresh.get_mut(id).unwrap().end.day = "2027-01-15".into();
        check_detail(
            &mut fresh,
            &projects(&db).unwrap(),
            start + DAY,
            &mut h,
            unexpected,
        )
        .await;
        check_detail(&mut fresh, &[], start + 40 * DAY, &mut h, unexpected).await;
        assert!(h.detail_checks.is_empty());
    }
    #[test]
    fn unrelated_front_page_is_distinct_from_a_failed_scrape() {
        let catalog = members();
        let unrelated = sample("sample-2027-calendar")
            .replace("Ookami Mio 8th Anniversary", "Sample 2027 Calendar");
        assert!(cards(&unrelated, &catalog, stamp()).unwrap().is_empty());
        assert!(cards("<main>Unavailable</main>", &catalog, stamp()).is_err());
        let campaign = sample("ookami-mio-8th-anniversary-merch-complete-set");
        let mixed = cards(&(unrelated + &campaign), &catalog, stamp()).unwrap();
        assert_eq!(mixed.len(), 1);
        assert_eq!(mixed[0].id, "shop_ookamimio_anniversary_8th");
    }
    #[test]
    fn products_require_a_matching_owner_and_active_physical_sale() {
        let goods = sample("ookami-mio-8th-anniversary-merch-complete-set");
        let body = sample("ookami-mio-8th-anniversary-rubber-mat")
            + &goods
            + &sample("ookami-mio-8th-anniversary-merch-complete-set-limited-edition");
        let rows = cards(&body, &members(), stamp()).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].url.ends_with("-complete-set"));
        assert_eq!(rows[0].id, "shop_ookamimio_anniversary_8th");
        assert_eq!(
            rows[0].cover,
            "https://shop.geekjack.net/cdn/shop/files/cover.jpg"
        );
        for bad in [
            goods.replace("Ookami Mio", "Other Artist"),
            goods.replace("/products/", "https://invalid.test/products/"),
            goods.replace("20270112", "20261212"),
            goods.replace("20261207", "20261225"),
            goods.replace("20270112", ""),
            goods.replace(
                "<noscript>",
                "<span class='ProductItem__Label--soldOut'></span><noscript>",
            ),
            goods.replace("ookami-mio-", "nakiri-ayame-"),
        ] {
            assert!(cards(&bad, &members(), stamp())
                .unwrap_or_default()
                .is_empty());
        }
        assert!(cards("429", &members(), stamp()).is_err());
        assert!(!product_link(
            "https://shop.geekjack.net.invalid/products/abc"
        ));
    }
    #[test]
    fn independent_sales_keep_the_card_and_both_reminders() {
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let mut item = cards(
            &sample("ookami-mio-8th-anniversary-merch-complete-set"),
            &members(),
            stamp(),
        )
        .unwrap()
        .pop()
        .unwrap();
        let url = format!("{SHOP}/products/ookamimio_anniversary_8th");
        let mut p = new_item("周年纪念", &url, "");
        p.id = item.id.clone();
        p.section = "goods".into();
        let mut official = item.end.clone();
        official.time = "18:00".into();
        let first = official.timestamp().unwrap();
        p.deadlines = vec![cutoff(Kind::Sale, official, &url)];
        p.listed_until = first;
        update(&db, p, stamp()).unwrap();
        item.end.day = "2027-01-14".into();
        item.end.time = "16:00".into();
        let second = item.end.timestamp().unwrap();
        let geek = item.url.clone();
        merge(&db, item, stamp()).unwrap();
        let rows = projects(&db).unwrap();
        assert_eq!(rows.len(), 1);
        let p = &rows[0];
        assert_eq!(
            p.listed_until, second,
            "must stay recent past the official cutoff"
        );
        let agenda = p.agenda();
        assert_eq!(agenda.len(), 2);
        assert_ne!(agenda[0].id, agenda[1].id);
        assert!(agenda
            .iter()
            .any(|n| n.url == url && n.when.timestamp() == Some(first)));
        assert!(agenda
            .iter()
            .any(|n| n.url == geek && n.when.timestamp() == Some(second)));
        let follow = Follow {
            project_id: p.id.clone(),
            kinds: vec![Kind::Sale],
            ..Default::default()
        };
        for time in [
            first - DAY,
            first - 1,
            first + 1,
            second - DAY,
            second - 1,
            second,
        ] {
            tick(&db, &rows, std::slice::from_ref(&follow), time).unwrap();
        }
        let alerts = alert_rows(&db).unwrap();
        assert_eq!(alerts.len(), 2);
        assert_eq!(alerts[0].deadline, second);
        assert_eq!(alerts[1].deadline, first);
        assert!(alerts[0].message.contains("Geek Jack"));
        assert!(alerts[1].message.contains("官方商店"));
    }
    #[tokio::test]
    async fn official_refresh_after_first_cutoff_preserves_geek_sale() {
        let temp =
            std::env::temp_dir().join(format!("holobox-stores-{}-{}", std::process::id(), now()));
        std::fs::create_dir(&temp).unwrap();
        let app = App::open(temp.clone(), None).unwrap();
        let mut item = cards(
            &sample("ookami-mio-8th-anniversary-merch-complete-set"),
            &app.members,
            stamp(),
        )
        .unwrap()
        .pop()
        .unwrap();
        item.end.day = "2027-01-14".into();
        item.end.time = "18:00".into();
        let end = item.end.timestamp().unwrap();
        let url = format!("{SHOP}/products/ookamimio_anniversary_8th");
        let mut official = new_item("周年纪念", &url, "");
        official.id = item.id.clone();
        official.section = "goods".into();
        official.talents = vec![item.member.clone()];
        {
            let db = app.db().unwrap();
            merge(&db, item, stamp()).unwrap();
            let notice = super::super::tests::post_example();
            db.execute(
                "INSERT INTO project_posts VALUES(?1,?2,?3)",
                params![notice.id, notice.published_at, encode(&notice).unwrap()],
            )
            .unwrap();
        }
        let mut health = ShopHealth::default();
        for t in [stamp(), end - DAY] {
            save_listings(
                &app,
                None,
                t,
                &mut health,
                BTreeMap::from([(official.id.clone(), official.clone())]),
                true,
            )
            .await
            .unwrap();
            let p = get_project(&app.db().unwrap(), &official.id)
                .unwrap()
                .unwrap();
            assert_eq!(p.status, "scheduled");
            assert_eq!(p.deadlines.len(), 2);
            assert_eq!(store_until(&p, false), end - 2 * DAY);
            assert_eq!(store_until(&p, true), end);
            assert_eq!(p.listed_until, end);
        }
        drop(app);
        std::fs::remove_dir_all(temp).unwrap();
    }
    #[test]
    fn legacy_geek_id_and_opt_out_survive_official_announcement() {
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let mut item = cards(
            &sample("ookami-mio-8th-anniversary-merch-complete-set"),
            &members(),
            stamp(),
        )
        .unwrap()
        .pop()
        .unwrap();
        item.end.time = "18:00".into();
        merge(&db, item, stamp()).unwrap();
        let mut p = projects(&db).unwrap().pop().unwrap();
        // A 0.4.3 alert already delivered for Geek Jack must retain its ID.
        p.deadlines[0].id = "sale".into();
        let time = p.deadlines[0].when.timestamp().unwrap();
        let mut rule = Follow {
            project_id: p.id.clone(),
            kinds: vec![Kind::Sale],
            ..Default::default()
        };
        tick(
            &db,
            std::slice::from_ref(&p),
            std::slice::from_ref(&rule),
            time - 3600,
        )
        .unwrap();
        let notice = super::super::tests::post_example();
        let updated = announcement_goods(&[notice], &[p], &members(), stamp());
        assert_eq!(updated.len(), 1);
        let p = &updated[0];
        assert_eq!(p.deadlines.len(), 2);
        assert_eq!(sale_deadline(p, true).unwrap().id, "sale");
        assert_ne!(sale_deadline(p, false).unwrap().id, "sale");
        assert_eq!(p.sources.len(), 3);
        rule.muted_sale_stores = vec!["official".into()];
        tick(&db, &updated, std::slice::from_ref(&rule), time - 3500).unwrap();
        assert_eq!(alert_rows(&db).unwrap().len(), 1);
        rule.muted_sale_stores = vec!["geekJack".into()];
        tick(&db, &updated, &[rule], time - 3400).unwrap();
        assert_eq!(alert_rows(&db).unwrap().len(), 2);
    }
    #[test]
    fn no_time_guess_across_stores_or_date_changes() {
        let url = format!("{SHOP}/products/example");
        let geek = format!("{PRODUCT}test");
        let mut p = new_item("周年周边", &url, "");
        let mut end = at(stamp() + DAY);
        set_sale(&mut p, end.clone(), &geek);
        end.time.clear();
        set_sale(&mut p, end.clone(), &url);
        set_sale(&mut p, end.clone(), &geek);
        assert!(sale_deadline(&p, false).unwrap().when.time.is_empty());
        assert!(!sale_deadline(&p, true).unwrap().when.time.is_empty());
        end.day = "2026-12-18".into();
        set_sale(&mut p, end, &geek);
        assert!(p.agenda().iter().all(|n| n.when.timestamp().is_none()));
        refresh_sale_status(&mut p, stamp());
        assert_eq!(
            p.listed_until,
            jst()
                .with_ymd_and_hms(2026, 12, 19, 0, 0, 0)
                .unwrap()
                .timestamp()
        );
        let at_end = p.listed_until;
        refresh_sale_status(&mut p, at_end);
        assert_eq!(p.status, "cancelled");
    }
    #[test]
    fn store_links_share_one_project_and_keep_verified_reminders() {
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let item = || {
            cards(
                &sample("ookami-mio-8th-anniversary-merch-complete-set"),
                &members(),
                stamp(),
            )
            .unwrap()
            .pop()
            .unwrap()
        };
        merge(&db, item(), stamp()).unwrap();
        let mut p = projects(&db).unwrap().pop().unwrap();
        assert!(p.agenda()[0].when.timestamp().is_none());
        assert_eq!(
            p.listed_until,
            jst()
                .with_ymd_and_hms(2027, 1, 13, 0, 0, 0)
                .unwrap()
                .timestamp()
        );
        let text = "<main>Order Period: December 7, 2026 to 18:00, January 12, 2027 (JST)</main>";
        assert_eq!(detail_time(text, "2027-01-12").as_deref(), Some("18:00"));
        assert_eq!(detail_time(text, "2027-01-13"), None);
        assert_eq!(detail_time(&text.replace("JST", "EST"), "2027-01-12"), None);
        p.official_url = format!("{SHOP}/products/ookamimio_anniversary_8th");
        p.sources = vec![p.official_url.clone()];
        let d = &mut p.deadlines[0];
        d.id = "sale".into();
        d.url = p.official_url.clone();
        d.source_url = d.url.clone();
        d.when.time = "18:00".into();
        p.listed_until = d.when.timestamp().unwrap();
        update(&db, p.clone(), stamp()).unwrap();
        merge(&db, item(), stamp()).unwrap();
        merge(&db, item(), stamp()).unwrap();
        let rows = projects(&db).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].sources.len(), 2);
        assert_eq!(rows[0].agenda().len(), 2);
        assert!(rows[0].agenda()[1].when.timestamp().is_none());
        assert!(rows[0].listed_until > p.listed_until);
        assert_eq!(rows[0].agenda()[0].url, p.official_url);

        // A conflicting date cannot replace a confirmed official deadline.
        let mut conflict = item();
        conflict.end.day = "2027-01-14".into();
        merge(&db, conflict, stamp()).unwrap();
        let changed = projects(&db).unwrap().pop().unwrap();
        assert_eq!(changed.agenda()[0].when.timestamp(), Some(p.listed_until));
        assert_eq!(changed.agenda()[1].when.day, "2027-01-14");
        assert!(due(&changed.agenda()[1], p.listed_until).is_none());
        assert!(changed.listed_until > p.listed_until + DAY);
    }
    #[test]
    fn official_backoff_preserves_the_other_store_and_expiry() {
        let legacy: ShopHealth =
            decode(r#"{"lastSuccess":null,"error":"429","listings":2,"retryAfter":1797353252}"#)
                .unwrap();
        assert_eq!(legacy.geek_jack.next_poll, 0);
        assert!(!store_due(stamp() + 1800, true, stamp() + 299));
        assert!(store_due(stamp() + 1800, true, stamp() + 300));
        assert!(!store_due(stamp() + 1800, false, stamp() + 300));
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        let row = cards(
            &sample("ookami-mio-8th-anniversary-merch-complete-set"),
            &members(),
            stamp(),
        )
        .unwrap()
        .pop()
        .unwrap();
        merge(&db, row, stamp()).unwrap();
        let p = projects(&db).unwrap().pop().unwrap();
        let mut state = legacy;
        state.geek_jack.last_success = Some(stamp());
        count(&mut state.geek_jack, &[&p], stamp());
        db.execute(
            "INSERT INTO project_feed_health VALUES('shop',?1)",
            [encode(&state).unwrap()],
        )
        .unwrap();
        let saved = shop_health(&db).unwrap();
        assert_eq!(saved.geek_jack.last_success, Some(stamp()));
        assert_eq!(saved.geek_jack.listings, 1);
        assert_eq!(saved.error.as_deref(), Some("429"));
        assert_eq!(p.status, "scheduled");
        assert!(p.listed_until > stamp() + 36 * 3600);
    }
    #[test]
    #[ignore = "uses public store pages with a fresh temporary database"]
    fn live_storefronts() {
        let folder = std::path::PathBuf::from(std::env::var("HOLOBOX_QA").unwrap());
        assert!(folder.starts_with("/tmp") && folder.join("qa-only").exists());
        assert!(!folder.join("holo-box.sqlite3").exists());
        let app = App::open(folder, None).unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(super::super::sync_shop(
                &app,
                &crate::http_client().unwrap(),
                now(),
            ))
            .unwrap();
        let health = shop_health(&app.db().unwrap()).unwrap();
        println!(
            "official {:?} {} Geek Jack {:?} {}",
            health.error, health.listings, health.geek_jack.error, health.geek_jack.listings
        );
        assert!(health.last_success.is_some() || health.geek_jack.last_success.is_some());
    }
    #[test]
    #[ignore = "reads locally captured storefront HTML"]
    fn captured_storefront() {
        let path = std::path::PathBuf::from(std::env::var("HOLOBOX_STOREFRONT").unwrap());
        let read = |name: &str| std::fs::read_to_string(path.join(name)).unwrap();
        let members = members();
        let index = directory(&read("main"), &members).unwrap();
        println!("members {} {:?}", index.len(), &index[..5]);
        let db = Connection::open_in_memory().unwrap();
        schema(&db).unwrap();
        for p in shop_items(&read("off"), &members).unwrap() {
            update(&db, p, stamp()).unwrap();
        }
        for name in ["home", "mio", "ayame"] {
            let page = read(name);
            let rows = cards(&page, &members, stamp()).unwrap();
            // A later capture can have only unrelated merchandise on the
            // front page. Both dated creator shelves must still match by ID.
            let expected = match name {
                "mio" => Some("shop_ookamimio_anniversary_8th"),
                "ayame" => Some("shop_nakiriayame_birthday_2026"),
                _ => None,
            };
            if let Some(id) = expected {
                assert!(rows.iter().any(|r| r.id == id), "missing {id} on {name}");
            } else {
                let doc = Html::parse_document(&page);
                let links = Selector::parse(".ProductItem__Title a[href^='/products/']").unwrap();
                let titles: Vec<_> = doc.select(&links)
                    .map(|a| a.text().collect::<String>().to_ascii_lowercase()).collect();
                assert!(!titles.is_empty());
                let themed = titles.iter().any(|s| s.contains("birthday") || s.contains("anniversary"));
                assert_eq!(!rows.is_empty(), themed, "unexpected front page results");
            }
            for row in rows {
                println!("{name}: {} {} {}", row.id, row.end.day, row.cover.len());
                assert!(!row.cover.is_empty());
                merge(&db, row, stamp()).unwrap();
            }
        }
        let items = projects(&db).unwrap();
        assert_eq!(
            items
                .iter()
                .filter(|p| p.id == "shop_nakiriayame_birthday_2026")
                .count(),
            1
        );
        assert!(items
            .iter()
            .any(|p| p.id == "shop_ookamimio_anniversary_8th" && p.sources.len() == 2));
    }
}
