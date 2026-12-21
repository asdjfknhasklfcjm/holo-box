use super::*;
use chrono::{Datelike, NaiveDate};
use regex::Regex;
pub(super) fn products(source: &Source, body: &str) -> Result<Vec<Event>> {
    let doc = Html::parse_document(body);
    let base = url::Url::parse(source.2).unwrap();
    let jp = source.2.starts_with("https://hololive-");
    let mut events = vec![];
    let date = Regex::new(r"(\d{4})年(\d{1,2})月(\d{1,2})日").unwrap();
    let weekday = Regex::new(r" \([A-Za-z]+\)").unwrap();
    for row in doc.select(&sel("li")) {
        if row
            .select(&sel(".cate.boosters, .cate.decks, .cate.specials"))
            .next()
            .is_none()
        {
            continue;
        }
        let Some(url) = row
            .select(&sel("a[href*='/products/post/']"))
            .next()
            .and_then(|a| a.attr("href"))
            .and_then(|u| base.join(u).ok())
            .filter(|u| u.origin() == base.origin())
        else {
            continue;
        };
        let Some(title) = row.select(&sel(".ttl")).next().map(txt) else {
            continue;
        };
        let release = row
            .select(&sel(".info dd"))
            .next()
            .map(txt)
            .unwrap_or_default();
        let day = if jp {
            date.captures(&release).and_then(|m| {
                NaiveDate::from_ymd_opt(m[1].parse().ok()?, m[2].parse().ok()?, m[3].parse().ok()?)
            })
        } else {
            NaiveDate::parse_from_str(&weekday.replace(&release, ""), "%B %d, %Y").ok()
        };
        let topic = if jp {
            "日版新品"
        } else {
            "英文版新品"
        };
        let cover = row
            .select(&sel(".image img"))
            .next()
            .and_then(|a| a.attr("src"))
            .filter(|v| v.starts_with("https://"))
            .unwrap_or_default();
        let id = format!(
            "game-ocg-{}-{}",
            if jp { "jp" } else { "en" },
            url.path()
                .trim_end_matches('/')
                .rsplit('/')
                .next()
                .unwrap_or_default()
        );
        let title = title
            .replace("hololive OFFICIAL CARD GAME ", "")
            .replace("ブースターパック", "补充包")
            .replace("ハイパフォーマンスデッキ", "高性能预组")
            .replace("推し ", "推卡 ")
            .replace("響咲リオナ", "响咲莉欧娜")
            .replace("桃鈴ねね", "桃铃音音")
            .replace("Booster Pack", "补充包")
            .replace("Live Start Deck", "直播起始牌组");
        let date = day.map(|d| d.to_string()).unwrap_or_default();
        let nodes = day
            .map(|d| {
                vec![Node {
                    id: "release".into(),
                    kind: "start".into(),
                    label: "发售".into(),
                    when: d.to_string(),
                }]
            })
            .unwrap_or_default();
        events.push(Event {
            id,
            game: "ocg".into(),
            topic: topic.into(),
            title,
            date,
            source: source.1.into(),
            url: url.to_string(),
            desc: if day.is_some() {
                String::new()
            } else {
                "发售日待定".into()
            },
            cover: cover.into(),
            nodes,
            checked: 0,
            outfits: vec![],
        })
    }
    if events.is_empty() {
        return Err("商品列表暂不可读".into());
    }
    Ok(events)
}
fn when(m: &regex::Captures) -> Option<String> {
    let date = NaiveDate::from_ymd_opt(m[1].parse().ok()?, m[2].parse().ok()?, m[3].parse().ok()?)?;
    if date.year() < 2024 {
        return None;
    }
    if let (Some(h), Some(min)) = (m.get(4), m.get(5)) {
        let t = date.and_hms_opt(h.as_str().parse().ok()?, min.as_str().parse().ok()?, 0)?;
        return Some(format!("{}+09:00", t.format("%Y-%m-%dT%H:%M:%S")));
    }
    Some(date.to_string())
}
// Only accept explicit, self-contained ranges from Japanese announcements.
// Never turn an article's publication timestamp into a release time.
pub(super) fn ranges(html: &str) -> Vec<Node> {
    let doc = Html::parse_document(html);
    let re=Regex::new(r"(\d{4})[年/](\d{1,2})[月/](\d{1,2})日?\s*(?:[（(][月火水木金土日祝・]+[)）])?\s*(?:(\d{1,2}):(\d\d))?").unwrap();
    let mut spans = BTreeMap::new();
    let mut previous = String::new();
    for line in doc.select(&sel(
        ".pagedoc-body p,.gdb-article p, .NewsDetail__body p, .pagedoc-body li",
    )) {
        let t = txt(line);
        if t.contains("中止") || t.contains("延期") {
            return vec![];
        }
        let list: Vec<_> = re.captures_iter(&t).collect();
        let scope = t
            .split("20")
            .next()
            .map(str::trim)
            .filter(|x| !x.is_empty())
            .unwrap_or(&previous);
        let topic = if scope.contains("ガチャ") {
            "招募"
        } else if scope.contains("イベント") {
            "活动"
        } else {
            ""
        };
        previous = if list.is_empty() && t.chars().count() < 32 {
            t.clone()
        } else {
            String::new()
        };
        for w in list.windows(2) {
            let gap = t[w[0].get(0).unwrap().end()..w[1].get(0).unwrap().start()].trim();
            if !matches!(gap, "～" | "~" | "〜" | "から" | "－" | "-") {
                continue;
            }
            if let (Some(a), Some(b)) = (when(&w[0]), when(&w[1])) {
                if b > a {
                    spans.entry((a, b)).or_insert(topic);
                }
            }
        }
    }
    let mut out = vec![];
    for (i, ((a, b), topic)) in spans.into_iter().take(12).enumerate() {
        for (kind, label, when) in [("start", "开始", a), ("end", "截止", b)] {
            let mut id = format!("{kind}-{when}").replace(':', "");
            if out.iter().any(|n: &Node| n.id == id) {
                id.push_str(&format!("-{i}"));
            }
            out.push(Node {
                id,
                kind: kind.into(),
                label: if topic.is_empty() {
                    format!("时段 {} · {label}", i + 1)
                } else {
                    format!("{topic} · {label}")
                },
                when,
            });
        }
    }
    out
}
pub(super) async fn enrich(client: &Client, events: &mut [Event], old: &[Event]) {
    let mut left = 3;
    let mut sorted = events.iter_mut().collect::<Vec<_>>();
    sorted.sort_by_key(|e| old.iter().find(|o| o.id == e.id).map_or(0, |o| o.checked));
    for e in sorted {
        if let Some(previous) = old.iter().find(|o| o.id == e.id && o.title == e.title) {
            e.checked = previous.checked;
            e.nodes = previous.nodes.clone();
            e.outfits = previous.outfits.clone()
        }
        if left == 0
            || now() - e.checked < 43200
            || (!matches!(e.topic.as_str(), "活动" | "卡池" | "预告") && e.game != "dori")
            || e.url.contains("/gamedb/15524/articles/67387")
            || e.url.contains("/camp-261126")
        {
            continue;
        }
        left -= 1;
        if let Ok(html) = get(client, &e.url).await {
            if e.game == "dori" {
                let featured = super::dori::outfits(&html);
                if !featured.is_empty() {
                    e.outfits = featured;
                }
            }
            let nodes = ranges(&html);
            if !nodes.is_empty() || html.contains("中止") || html.contains("延期") {
                e.nodes = nodes
            }
            e.checked = now();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn event_and_banner_share_start() {
        let rows=ranges("<div class='gdb-article'><p>イベント開催期間</p><p>2026/1/1～2026/1/2</p><p>ガチャ開催期間2026/1/1～2026/1/3</p></div>");
        assert_eq!(rows.len(), 4);
        assert_ne!(rows[0].id, rows[2].id);
        assert_eq!(rows[1].label, "活动 · 截止");
        assert_eq!(rows[3].label, "招募 · 截止");
    }
    #[test]
    fn explicit_only() {
        let t="<div class='gdb-article'><p>更新 2026年12月14日</p><p>2026年12月16日（水）20:00～2026年12月24日（木）19:59</p><p>2026年12月16日（水）20:00～2026年12月24日（木）19:59</p><p>2027/1/2 ~ 2027/1/3</p></div>";
        let rows = ranges(t);
        assert_eq!(rows.len(), 4);
        assert_eq!(rows[0].when, "2026-12-16T20:00:00+09:00");
        assert_eq!(rows[3].when, "2027-01-03");
    }
}
