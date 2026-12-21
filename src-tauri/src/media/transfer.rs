//! Resumable downloads for the two public Bilibili DASH tracks. CDN URLs can
//! rotate between attempts. Never append bytes until the returned interval
//! AND the end of the previous partial download agree.
use super::{check_stop, download_error, error, AtomicBool, Path, PathBuf, Result};
use reqwest::{header, Client, StatusCode};
use std::io::SeekFrom;
use tokio::io::{AsyncReadExt, AsyncSeekExt, AsyncWriteExt};
const OVERLAP: u64 = 16 * 1024;
const INTERRUPTED: &str = "B 站传输中断，重试时将尝试续传";
const INCOMPLETE: &str = "B 站传输未完成，可以重试";

fn interval(header: &str, start: u64, length: Option<u64>) -> Option<(u64, u64)> {
    let (range, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (begin, end) = range.split_once('-')?;
    let end = end.parse::<u64>().ok()?.checked_add(1)?;
    let total = total.parse::<u64>().ok()?;
    (begin.parse::<u64>().ok()? == start
        && end > start
        && total >= end
        && length.is_none_or(|n| n == end - start))
    .then_some((end, total))
}

async fn tail(file: &Path) -> Result<(u64, Vec<u8>)> {
    let mut f = match tokio::fs::File::open(file).await {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((0, vec![])),
        r => r.map_err(error)?,
    };
    let n = f.metadata().await.map_err(error)?.len();
    let start = n.saturating_sub(OVERLAP);
    f.seek(SeekFrom::Start(start)).await.map_err(error)?;
    let mut bytes = vec![0; (n - start) as usize];
    f.read_exact(&mut bytes).await.map_err(error)?;
    Ok((start, bytes))
}

pub(super) async fn receive(
    client: &Client,
    urls: Vec<url::Url>,
    referer: &str,
    completed: PathBuf,
    cancel: &AtomicBool,
    mut progress: impl FnMut(f64),
) -> Result<PathBuf> {
    let partial = completed.with_extension("part");
    let tag_path = completed.with_extension("etag");
    let mut damaged = false;
    'server: for url in urls {
        let mut restart = false;
        let mut restarted = false;
        // Each response must make measurable progress. Some CDNs cap a
        // single 206 response rather than serving the entire requested tail.
        loop {
            check_stop(cancel)?;
            if restart && restarted {
                continue 'server;
            }
            restarted |= restart;
            let (start, previous) = if restart {
                (0, Vec::new())
            } else {
                tail(&partial).await?
            };
            let mut request = client
                .get(url.clone())
                .header(header::REFERER, referer)
                .header(header::ACCEPT_ENCODING, "identity")
                .header(header::RANGE, format!("bytes={start}-"));
            let mut tag = None;
            if start > 0 {
                tag = tokio::fs::read_to_string(&tag_path)
                    .await
                    .ok()
                    .filter(|s| s.len() < 512 && s.starts_with('"') && s.ends_with('"'));
                if let Some(ref value) = tag {
                    request = request.header(header::IF_RANGE, value)
                }
            }
            let Ok(mut response) = request.send().await else {
                continue 'server;
            };
            check_stop(cancel)?;
            if response.status() == StatusCode::RANGE_NOT_SATISFIABLE && start > 0 {
                restart = true;
                continue;
            }
            let headers = response.headers();
            if headers
                .get(header::CONTENT_TYPE)
                .and_then(|x| x.to_str().ok())
                .is_some_and(|v| v.starts_with("text/") || v.contains("json") || v.contains("xml"))
            {
                continue 'server;
            }
            let etag = headers
                .get(header::ETAG)
                .and_then(|x| x.to_str().ok())
                .filter(|v| v.len() < 512 && v.starts_with('"') && v.ends_with('"'))
                .map(str::to_owned);
            let (offset, end, total) = match response.status() {
                StatusCode::OK => {
                    let Some(n) = response.content_length().filter(|v| *v > 0) else {
                        continue 'server;
                    };
                    (0, n, n)
                }
                StatusCode::PARTIAL_CONTENT => {
                    let Some((end, total)) = headers
                        .get(header::CONTENT_RANGE)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|s| interval(s, start, response.content_length()))
                    else {
                        continue 'server;
                    };
                    if start > 0
                        && (total < start + previous.len() as u64 || (tag.is_some() && tag != etag))
                    {
                        restart = true;
                        continue;
                    }
                    if end < total && end - start <= OVERLAP {
                        continue 'server;
                    }
                    (start, end, total)
                }
                _ => continue 'server,
            };
            let check = offset > 0;
            // For a full restart, leave the original partial in place until
            // the first bytes of the replacement have arrived.
            let mut file: Option<tokio::fs::File> = None;
            let mut received = offset;
            let mut matched = 0;
            let mut invalid = false;
            while let Some(chunk) = response.chunk().await.map_err(|_| INTERRUPTED)? {
                check_stop(cancel)?;
                if chunk.is_empty() {
                    continue;
                }
                if chunk.len() as u64 > end - received {
                    return Err(INCOMPLETE.into());
                }
                let n = if check {
                    (previous.len() - matched).min(chunk.len())
                } else {
                    0
                };
                if previous[matched..matched + n] != chunk[..n] {
                    invalid = true;
                    break;
                }
                matched += n;
                received += chunk.len() as u64;
                if n == chunk.len() {
                    continue;
                }
                if file.is_none() {
                    let f = tokio::fs::OpenOptions::new()
                        .create(!check)
                        .write(true)
                        .append(check)
                        .truncate(!check)
                        .open(&partial)
                        .await
                        .map_err(error)?;
                    if check
                        && f.metadata().await.map_err(error)?.len()
                            != offset + previous.len() as u64
                    {
                        return Err(INCOMPLETE.into());
                    }
                    if !check {
                        tokio::fs::write(&tag_path, etag.as_deref().unwrap_or(""))
                            .await
                            .map_err(error)?;
                    }
                    file = Some(f);
                }
                if let Some(f) = &mut file {
                    f.write_all(&chunk[n..])
                        .await
                        .map_err(|e| download_error(&e.to_string()))?;
                }
                progress(received as f64 / total as f64);
            }
            if invalid {
                restart = true;
                continue;
            }
            if let Some(f) = &mut file {
                f.flush().await.map_err(error)?;
                f.sync_all().await.map_err(error)?
            }
            drop(file);
            if received != end || tokio::fs::metadata(&partial).await.map_err(error)?.len() != end {
                damaged = true;
                continue 'server;
            }
            if end < total {
                restart = false;
                continue;
            }
            check_stop(cancel)?;
            tokio::fs::rename(&partial, &completed)
                .await
                .map_err(error)?;
            let _ = tokio::fs::remove_file(tag_path).await;
            progress(1.);
            return Ok(completed);
        }
    }
    Err(if damaged {
        INCOMPLETE
    } else {
        "B 站公开播放流暂不可达，可以重试或关联已有文件"
    }
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{http::HeaderMap, response::IntoResponse, routing::get, Router};
    use std::sync::{Arc, Mutex};

    #[test]
    fn reject_overlapping_misaligned_or_unbounded_ranges() {
        assert_eq!(interval("bytes 8-19/20", 8, Some(12)), Some((20, 20)));
        assert_eq!(interval("bytes 8-19/21", 8, None), Some((20, 21)));
        for bad in [
            "bytes 0-19/20",
            "bytes 8-19/19",
            "bytes 8-6/20",
            "bytes 8-19/*",
            "bytes 8-18446744073709551615/20",
            "bytes */19",
        ] {
            assert_eq!(interval(bad, 8, None), None);
        }
        assert_eq!(interval("bytes 8-19/20", 8, Some(11)), None);
    }

    #[tokio::test]
    async fn recover_interrupted_public_tracks_without_mixing_versions() {
        let dir = std::env::temp_dir().join(format!(
            "hb-track-test-{}-{}",
            std::process::id(),
            chrono::Utc::now().timestamp_micros()
        ));
        std::fs::create_dir(&dir).unwrap();
        let payload = (0..81235).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        let bytes = Arc::new(payload.clone());
        let seen = Arc::new(Mutex::new(Vec::<usize>::new()));
        let log = seen.clone();
        let app = Router::new()
            .route(
                "/track",
                get(move |headers: HeaderMap| {
                    let data = bytes.clone();
                    let log = log.clone();
                    async move {
                        let request = headers[header::RANGE].to_str().unwrap();
                        let start = request
                            .strip_prefix("bytes=")
                            .unwrap()
                            .strip_suffix('-')
                            .unwrap()
                            .parse::<usize>()
                            .unwrap();
                        log.lock().unwrap().push(start);
                        if start >= data.len() {
                            return StatusCode::RANGE_NOT_SATISFIABLE.into_response();
                        }
                        let stop = (start + 32768).min(data.len());
                        (
                            StatusCode::PARTIAL_CONTENT,
                            [
                                (
                                    header::CONTENT_RANGE,
                                    format!("bytes {start}-{}/{}", stop - 1, data.len()),
                                ),
                                (header::ETAG, "\"current\"".to_string()),
                            ],
                            data[start..stop].to_vec(),
                        )
                            .into_response()
                    }
                }),
            )
            .route("/denied", get(|| async { "Sign in required" }));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        let client = Client::builder().no_proxy().build().unwrap();
        let track = url::Url::parse(&format!("{base}/track")).unwrap();
        let denied = url::Url::parse(&format!("{base}/denied")).unwrap();
        let cancel = AtomicBool::new(false);
        for (i, (old, tag, reset)) in [
            (payload.clone(), "", false), // crashed after the final byte, before rename
            (payload[..54000].to_vec(), "\"current\"", false),
            (vec![0; 54000], "", true), // mismatched overlap
            (payload[..54000].to_vec(), "\"old\"", true),
            (vec![0; 110000], "", true), // old part exceeds the new total
        ]
        .into_iter()
        .enumerate()
        {
            let output = dir.join(format!("video-{i}.m4s"));
            let part = output.with_extension("part");
            std::fs::write(&part, old).unwrap();
            std::fs::write(output.with_extension("etag"), tag).unwrap();
            let mut progress = 0.;
            receive(
                &client,
                vec![denied.clone(), track.clone()],
                &base,
                output.clone(),
                &cancel,
                |n| progress = n,
            )
            .await
            .unwrap();
            assert_eq!(progress, 1.);
            assert!(!part.exists());
            assert_eq!(std::fs::read(output).unwrap(), payload);
            let calls = std::mem::take(&mut *seen.lock().unwrap());
            assert_eq!(calls.contains(&0), reset, "{i} {calls:?}");
            if i == 0 {
                assert_eq!(calls, vec![payload.len() - OVERLAP as usize]);
            }
        }
        let output = dir.join("cancel.m4s");
        let part = output.with_extension("part");
        let before = &payload[..20000];
        std::fs::write(&part, before).unwrap();
        assert!(receive(
            &client,
            vec![denied],
            &base,
            output.clone(),
            &cancel,
            |_| {}
        )
        .await
        .is_err());
        cancel.store(true, std::sync::atomic::Ordering::Release);
        assert!(
            receive(&client, vec![track], &base, output.clone(), &cancel, |_| {})
                .await
                .is_err()
        );
        assert_eq!(std::fs::read(part).unwrap(), before);
        assert!(!output.exists());
        server.abort();
        let _ = server.await;
        std::fs::remove_dir_all(dir).unwrap();
    }
}
