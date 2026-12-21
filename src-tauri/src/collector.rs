//! Shared client for an optional companion collector.
use crate::{model::Snapshot, provider};
use reqwest::{header, StatusCode};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::Value;
use std::{
    io,
    path::{Path, PathBuf},
    time::Duration,
};

#[cfg(desktop)]
mod server;
#[cfg(desktop)]
pub(crate) use server::{rejected, serve, success, Output, Service};

// A saved policy can contain up to 2,000 followed and 2,000 muted accounts.
// A large material change must fit the exact same limit before entering the
// local outbox, or every subsequent edit will be permanently blocked.
pub(crate) const MAX_BATCH: usize = 4_000_000;

fn read_token(path: &Path) -> io::Result<String> {
    let token = std::fs::read_to_string(path)?.trim().to_owned();
    if token.len() != 64 || !token.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(io::Error::other("采集服务令牌须为 64 位十六进制字符"));
    }
    Ok(token)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ClientConfig {
    url: String,
    token_file: PathBuf,
}

pub struct Client {
    http: reqwest::Client,
    address: String,
    auth: header::HeaderValue,
    cache: PathBuf,
}

impl Client {
    pub fn load(data_dir: &Path) -> io::Result<Option<Self>> {
        let raw = match std::fs::read(data_dir.join("collector.json")) {
            Ok(raw) => raw,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        let config: ClientConfig = serde_json::from_slice(&raw)?;
        let url = provider::validated_url(&config.url).map_err(io::Error::other)?;
        if url.query().is_some() || url.fragment().is_some() {
            return Err(io::Error::other("采集服务地址不能包含查询参数或片段"));
        }
        let mut auth =
            header::HeaderValue::from_str(&format!("Bearer {}", read_token(&config.token_file)?))
                .map_err(io::Error::other)?;
        auth.set_sensitive(true);
        let mut http = reqwest::Client::builder()
            .timeout(Duration::from_secs(22))
            .connect_timeout(Duration::from_secs(3))
            .redirect(reqwest::redirect::Policy::none());
        if matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]")) {
            http = http.no_proxy();
        }
        Ok(Some(Self {
            http: http.build().map_err(io::Error::other)?,
            address: url.as_str().trim_end_matches('/').into(),
            auth,
            cache: data_dir.join("collector-cache.json"),
        }))
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub async fn get<T: DeserializeOwned>(&self, route: &str) -> Result<T, String> {
        self.request(
            self.http
                .get(format!("{}/v1/{route}", self.address))
                .timeout(Duration::from_secs(5)),
        )
        .await
    }

    pub async fn post<T: DeserializeOwned>(&self, route: &str, input: Value) -> Result<T, String> {
        self.request(
            self.http
                .post(format!("{}/v1/{route}", self.address))
                .json(&input),
        )
        .await
    }

    async fn request<T: DeserializeOwned>(
        &self,
        request: reqwest::RequestBuilder,
    ) -> Result<T, String> {
        let response = request
            .header(header::AUTHORIZATION, self.auth.clone())
            .send()
            .await
            .map_err(|_| "无法连接 Holo Box 采集服务")?;
        let status = response.status();
        if status == StatusCode::PAYLOAD_TOO_LARGE {
            return Err("采集服务拒绝了过大的操作，请确认两端版本一致并分批提交".into());
        }
        if !status.is_success() {
            return Err(crate::response::limited(response, 64 * 1024, "响应过大")
                .await
                .ok()
                .and_then(|body| serde_json::from_slice::<Value>(&body).ok())
                .and_then(|value| value["error"].as_str().map(str::to_owned))
                .unwrap_or_else(|| format!("采集服务返回 HTTP {}", status.as_u16())));
        }
        let bytes = crate::response::limited(response, 64 * 1024 * 1024, "响应过大").await?;
        serde_json::from_slice(&bytes).map_err(|_| "采集服务返回的数据无法读取".into())
    }

    pub fn cached(&self) -> Option<Snapshot> {
        let file = std::fs::File::open(&self.cache).ok()?;
        serde_json::from_reader(file).ok()
    }
}
