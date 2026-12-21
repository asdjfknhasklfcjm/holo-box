use crate::model::{now, Activity, Source};
use crate::provider::{image_url, validated_url, FeedResult};
use serde::Deserialize;
use url::Url;

const PAGE_SIZE: u64 = 100;
const WEB_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15";

pub struct CollectionId {
    pub owner: u64,
    season: u64,
}

impl CollectionId {
    pub fn from_link(input: &str) -> Result<Self, String> {
        let url = validated_url(input.trim())?;
        let path = url.path().trim_matches('/').split('/').collect::<Vec<_>>();
        match path.as_slice() {
            [owner, "lists", season]
                if url.host_str() == Some("space.bilibili.com")
                    && url.port().is_none()
                    && url
                        .query_pairs()
                        .all(|(key, value)| key != "type" || value == "season") =>
            {
                Self::from_ids(owner, season)
            }
            _ => Err("请填写 B 站空间的合集链接".into()),
        }
    }

    pub fn from_account(account: &str) -> Result<Self, String> {
        let (owner, season) = account.split_once('/').ok_or("B 站合集编号无效")?;
        Self::from_ids(owner, season)
    }

    fn from_ids(owner: &str, season: &str) -> Result<Self, String> {
        let numeric_id = |value: &str| value.parse::<u64>().ok().filter(|id| *id > 0);
        Ok(Self {
            owner: numeric_id(owner).ok_or("B 站空间 UID 无效")?,
            season: numeric_id(season).ok_or("B 站合集编号无效")?,
        })
    }

    pub fn account(&self) -> String {
        format!("{}/{}", self.owner, self.season)
    }

    pub fn api_url(&self, page: u64) -> Url {
        Url::parse(&format!("https://api.bilibili.com/x/polymer/web-space/seasons_archives_list?mid={}&season_id={}&sort_reverse=true&page_size={PAGE_SIZE}&page_num={page}", self.owner, self.season))
            .expect("B 站合集接口使用固定地址和数字参数")
    }

    fn referer(&self) -> String {
        format!(
            "https://space.bilibili.com/{}/lists/{}?type=season",
            self.owner, self.season
        )
    }

    async fn page(&self, client: &reqwest::Client, page: u64) -> Result<CollectionPage, String> {
        let request = client
            .get(self.api_url(page))
            .header(reqwest::header::USER_AGENT, WEB_AGENT)
            .header(reqwest::header::REFERER, self.referer());
        self.parse_page(&crate::download_body(request).await?, page)
    }

    fn parse_page(&self, body: &[u8], page: u64) -> Result<CollectionPage, String> {
        let data: CollectionPage = read_data(body, "录播合集")?;
        if data.meta.mid != self.owner || data.meta.season_id != self.season {
            return Err("合集与链接中的 UP 主不一致".into());
        }
        if data.page.page_num != page
            || data.page.page_size == 0
            || (data.archives.is_empty() && data.page.total > 0)
        {
            return Err("B 站返回的合集分页不完整".into());
        }
        Ok(data)
    }

    pub async fn title(&self, client: &reqwest::Client) -> Result<String, String> {
        let meta = self.page(client, 1).await?.meta;
        let title = if meta.title.trim().is_empty() {
            meta.name
        } else {
            meta.title
        };
        Ok(if title.trim().is_empty() {
            format!("合集 {}", self.season)
        } else {
            title
        })
    }

    pub async fn publisher(&self, client: &reqwest::Client) -> Result<String, String> {
        let url = format!(
            "https://api.bilibili.com/x/web-interface/card?mid={}",
            self.owner
        );
        let request = client
            .get(url)
            .header(reqwest::header::USER_AGENT, WEB_AGENT)
            .header(reqwest::header::REFERER, self.referer());
        let data: CardData = read_data(&crate::download_body(request).await?, "账号资料")?;
        if data.card.name.trim().is_empty() {
            return Err("B 站未返回合集发布者名称".into());
        }
        Ok(data.card.name)
    }

    pub async fn fetch(
        &self,
        client: &reqwest::Client,
        source: &Source,
    ) -> Result<FeedResult, String> {
        let first = self.page(client, 1).await?;
        let pages = first.page.total.div_ceil(first.page.page_size);
        let mut archives = first.archives;
        for number in 2..=pages {
            let mut page = self.page(client, number).await?;
            archives.append(&mut page.archives);
        }
        let timestamp = now();
        let publisher = source
            .publisher
            .clone()
            .unwrap_or_else(|| format!("UP 主 {}", self.owner));
        let mut seen = std::collections::HashSet::new();
        let activities = archives
            .into_iter()
            .filter(|archive| {
                archive.bvid.len() == 12
                    && archive.bvid.starts_with("BV")
                    && archive
                        .bvid
                        .bytes()
                        .all(|byte| byte.is_ascii_alphanumeric())
                    && !archive.title.trim().is_empty()
                    && seen.insert(archive.bvid.clone())
            })
            .map(|archive| archive.activity(source, &publisher, timestamp))
            .collect::<Vec<_>>();
        if pages > 0 && activities.is_empty() {
            return Err("合集没有返回有效的视频稿件".into());
        }
        Ok(FeedResult {
            activities,
            ..Default::default()
        })
    }
}

fn read_data<T: serde::de::DeserializeOwned>(body: &[u8], label: &str) -> Result<T, String> {
    #[derive(Deserialize)]
    struct Response<T> {
        code: i32,
        data: Option<T>,
    }
    let response: Response<T> =
        serde_json::from_slice(body).map_err(|_| format!("B 站{label}数据无法读取"))?;
    match (response.code, response.data) {
        (0, Some(data)) => Ok(data),
        (code, _) => Err(format!("B 站{label}接口返回 {code}")),
    }
}

#[derive(Deserialize)]
struct CollectionPage {
    meta: CollectionMeta,
    page: PageInfo,
    #[serde(default)]
    archives: Vec<Archive>,
}

#[derive(Deserialize)]
struct CollectionMeta {
    mid: u64,
    season_id: u64,
    #[serde(default)]
    title: String,
    #[serde(default)]
    name: String,
}

#[derive(Deserialize)]
struct PageInfo {
    page_num: u64,
    page_size: u64,
    total: u64,
}

#[derive(Deserialize)]
struct Archive {
    bvid: String,
    title: String,
    #[serde(default)]
    pubdate: i64,
    #[serde(default)]
    pic: String,
}

impl Archive {
    fn activity(self, source: &Source, publisher: &str, timestamp: i64) -> Activity {
        Activity {
            id: format!("bilibili:{}", self.bvid),
            platform: "bilibili".into(),
            kind: "live".into(),
            member_ids: source.member_id.iter().cloned().collect(),
            title: self.title,
            summary: String::new(),
            linked_youtube_ids: Vec::new(),
            url: format!("https://www.bilibili.com/video/{}", self.bvid),
            thumbnail: image_url(&self.pic),
            publisher: publisher.into(),
            role: source.role.clone(),
            published_at: if self.pubdate > 0 {
                self.pubdate
            } else {
                timestamp
            },
            date_unknown: self.pubdate <= 0,
            youtube_video_verified: false,
            youtube_replay_verified: false,
            received_at: timestamp,
            live_status: Some("ended".into()),
            status_at: None,
            room: None,
        }
    }
}

#[derive(Deserialize)]
struct CardData {
    card: Card,
}

#[derive(Deserialize)]
struct Card {
    name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_only_matching_bilibili_collections() {
        let id = CollectionId::from_link(
            "https://space.bilibili.com/3493137769040241/lists/8464299?type=season",
        )
        .unwrap();
        assert_eq!(id.account(), "3493137769040241/8464299");
        assert!(CollectionId::from_link(
            "https://space.bilibili.com/3493137769040241/lists/8464299?type=series"
        )
        .is_err());
        assert!(CollectionId::from_link(
            "https://example.com/3493137769040241/lists/8464299?type=season"
        )
        .is_err());
        let mut page = json!({"code": 0, "data": {
            "meta": {"mid": id.owner, "season_id": id.season},
            "page": {"page_num": 1, "page_size": 100, "total": 0}, "archives": []
        }});
        assert!(id.parse_page(page.to_string().as_bytes(), 1).is_ok());
        page["data"]["meta"]["mid"] = json!(1);
        assert!(id.parse_page(page.to_string().as_bytes(), 1).is_err());
    }
}
