//! Schedule retries without hammering a rate-limited feed. Retry-After is
//! captured at the HTTP boundary, never read from the response body.
use crate::model::Source;

pub fn http_failure(status: u16, raw: Option<&str>, now: i64) -> String {
    let seconds = raw
        .and_then(|s| {
            s.trim()
                .parse::<u64>()
                .ok()
                .map(|x| x.min(86400) as i64)
                .or_else(|| {
                    chrono::DateTime::parse_from_rfc2822(s)
                        .ok()
                        .map(|date| date.timestamp().saturating_sub(now).min(86400))
                })
        })
        .filter(|&x| x > 0);
    match seconds {
        Some(n) => format!("来源返回 HTTP {status} (Retry-After: {n})"),
        None => format!("来源返回 HTTP {status}"),
    }
}
pub(crate) fn retry_after(message: &str) -> i64 {
    message
        .split("(Retry-After: ")
        .skip(1)
        .filter_map(|s| s.split_once(')')?.0.parse::<i64>().ok())
        .max()
        .unwrap_or(0)
        .clamp(0, 86400)
}

pub(crate) fn youtube_transient(reason: &str) -> bool {
    ["HTTP 502", "HTTP 503", "HTTP 504"]
        .iter()
        .any(|tag| reason.contains(tag))
}

// Alternate on subsequent polls. The first isolated 5xx may use one immediate fallback.
pub fn try_uploads(source: &Source) -> bool {
    source.kind == "youtube"
        && source.failures % 2 == 1
        && source.error.as_deref().is_some_and(|e| youtube_transient(e) && !e.contains("HTTP 429"))
}

pub fn can_refresh(source: &Source, clock: i64) -> bool {
    if source
        .last_attempt
        .is_some_and(|last| clock.saturating_sub(last) < 20)
    {
        return false;
    }
    let Some(error) = source.error.as_deref() else {
        return true;
    };
    if source.next_poll > clock && error.contains("HTTP 429") {
        return false;
    }
    source
        .last_attempt
        .is_none_or(|last| clock >= last.saturating_add(retry_after(error)))
}

// Network "online" fires on Wi-Fi changes and VPN reconnects. Recheck
// livestreams and local transport failures, not every healthy subscription.
// A server-side error must keep its backoff even if another fallback timed out.
pub fn resume_early(source: &Source, clock: i64) -> bool {
    if !source.enabled || source.manual || source.next_poll <= clock || !can_refresh(source, clock)
    {
        return false;
    }
    match source.error.as_deref() {
        None => matches!(source.kind.as_str(), "schedule" | "biliLive"),
        Some(reason) => {
            !reason.contains("HTTP ")
                && !reason.contains("返回 -")
                && ["网络连接失败", "连接超时", "传输中断", "DNS 解析失败", "代理连接失败"]
                    .iter()
                    .any(|s| reason.contains(s))
        }
    }
}

pub fn retry_delay(source: &Source, reason: &str) -> i64 {
    let failures = source.failures.saturating_sub(1);
    let delay = match source.kind.as_str() {
        "schedule" => {
            if failures == 0 {
                60
            } else {
                120
            }
        }
        "youtube" if reason.contains("HTTP 429") => 1800,
        "youtube"
            if youtube_transient(reason)
                || ["连接超时", "网络连接失败", "传输中断","DNS 解析失败","代理连接失败"].iter().any(|v| reason.contains(v)) =>
        {
            // One earlier retry after an isolated outage. After two failed
            // requests the total wait is at least the normal two intervals.
            let spread = source
                .account
                .bytes()
                .fold(0_i64, |h, c| (h * 31 + i64::from(c)) % 90);
            match failures {
                0 => 300 + spread,
                1 => 1500 + spread,
                2 => 2700 + spread,
                _ => 3600,
            }
        }
        "biliDynamic"
            if (reason.contains("连接超时") || reason.contains("HTTP 503"))
                && !["HTTP 429", "HTTP 412", "HTTP 403", "返回 -352"]
                    .iter()
                    .any(|s| reason.contains(s)) =>
        {
            (120 * (1_i64 << failures.min(3))).min(source.interval)
        }
        _ => source
            .interval
            .saturating_mul(1_i64 << source.failures.min(5))
            .clamp(60, 3600),
    };
    delay.max(retry_after(reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn youtube() -> Source {
        let mut s = Source::new(
            "youtube",
            None,
            "Channel",
            "UCdn5BQ06XqgXoAxIhbqw5Rg",
            "official",
        );
        s.failures = 1;
        s.error = Some(http_failure(503, None, 0));
        s
    }
    #[test]
    fn one_polled_fallback_then_cooldown_and_primary() {
        let mut s = youtube();
        assert!(try_uploads(&s));
        let d = retry_delay(&s, "来源返回 HTTP 503");
        assert!((300..390).contains(&d));
        s.failures = 2;
        assert!(!try_uploads(&s));
        assert!(d + retry_delay(&s, "来源返回 HTTP 503") >= 1800);
        for code in [403, 404, 429] {
            s.failures = 1;
            s.error = Some(http_failure(code, None, 0));
            assert!(!try_uploads(&s));
            assert!(retry_delay(&s, s.error.as_deref().unwrap()) >= 1800);
        }
    }
    #[test]
    fn reconnect_does_not_flood_healthy_or_restricted_feeds() {
        let mut s = youtube();
        s.enabled = true;
        s.last_attempt = Some(10);
        s.next_poll = 910;
        assert!(!resume_early(&s, 80));
        s.error = None;
        assert!(!resume_early(&s, 80));
        s.kind = "schedule".into();
        assert!(resume_early(&s, 80));
        assert!(!resume_early(&s, 12));
        for reason in [
            "来源返回 HTTP 429",
            "连接超时，RSSHub：来源返回 HTTP 503",
            "B 站返回 -352，连接超时",
        ] {
            s.error = Some(reason.into());
            assert!(!resume_early(&s, 80));
        }
        s.kind = "youtube".into();
        s.error = Some("网络连接失败".into());
        assert!(resume_early(&s, 80));
        s.enabled = false;
        assert!(!resume_early(&s, 80));
    }
    #[test]
    fn server_retry_after_is_honored_even_for_manual_refresh() {
        let mut s = youtube();
        s.last_attempt = Some(2000);
        s.next_poll = 6500;
        for message in [
            http_failure(503, Some("4500"), 2000),
            http_failure(503, Some("Thu, 01 Jan 1970 01:48:20 GMT"), 2000),
            "主源错误，RSSHub：来源返回 HTTP 503 (Retry-After: 4500)".to_string(),
        ] {
            assert_eq!(retry_delay(&s, &message), 4500);
            s.error = Some(message);
            assert!(!can_refresh(&s, 6499));
            assert!(can_refresh(&s, 6500));
        }
        assert_eq!(
            http_failure(503, Some("not-a-date"), 2000),
            "来源返回 HTTP 503"
        );
    }
}
