//! Bound small metadata responses even for chunked transfers. Video streams
//! and image downloads have their own incremental writers and size policies.
pub(crate) async fn limited(
    mut response: reqwest::Response,
    max: usize,
    too_large: &str,
) -> Result<Vec<u8>, String> {
    if response.content_length().is_some_and(|n| n > max as u64) {
        return Err(too_large.into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "传输中断")? {
        if chunk.len() > max - body.len() {
            return Err(too_large.into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    async fn mock(replies: &'static [u8]) -> reqwest::Response {
        let server = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = server.local_addr().unwrap();
        tokio::spawn(async move {
            let (mut conn, _) = server.accept().await.unwrap();
            let mut request = [0u8; 1024];
            assert!(conn.read(&mut request).await.unwrap() > 0);
            conn.write_all(replies).await.unwrap();
        });
        reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://{addr}"))
            .send()
            .await
            .unwrap()
    }
    #[tokio::test]
    async fn limit_is_enforced_with_or_without_content_length_and_with_truncation() {
        let chunked = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n";
        assert_eq!(
            limited(mock(chunked).await, 5, "limit").await.unwrap(),
            b"abcde"
        );
        assert_eq!(
            limited(mock(chunked).await, 4, "limit").await.unwrap_err(),
            "limit"
        );
        let incomplete = b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\n\r\nabc";
        assert_eq!(
            limited(mock(incomplete).await, 10, "limit")
                .await
                .unwrap_err(),
            "limit"
        );
        assert_eq!(
            limited(mock(incomplete).await, 12, "limit")
                .await
                .unwrap_err(),
            "传输中断"
        );
    }
}
