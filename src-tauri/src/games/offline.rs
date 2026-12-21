//! Offline, opt-in local model runtime. Only public strings pass through stdin.
use super::*;
use std::{collections::BTreeSet, path::Path, process::Stdio};
use tokio::io::AsyncWriteExt;
pub(super) fn bundled(id: &str) -> bool {
    static IDS: std::sync::OnceLock<BTreeSet<&'static str>> = std::sync::OnceLock::new();
    IDS.get_or_init(|| include_str!("printed.txt").lines().collect())
        .contains(id)
}
pub(super) async fn translate(dir: &Path, rows: &mut BTreeMap<String, Value>) -> Result<()> {
    let mut need = BTreeSet::new();
    for (id, row) in rows.iter() {
        if bundled(id) || row["zh"].is_array() {
            continue;
        }
        for s in [
            row["name"].as_str(),
            row["set"].as_str(),
            row["tag"].as_str(),
        ]
        .into_iter()
        .flatten()
        .chain(
            row["lines"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str),
        ) {
            if !s.trim().is_empty() {
                need.insert(s.to_string());
            }
        }
    }
    if need.is_empty() {
        return Ok(());
    }
    let python = dir.join("card-translator/bin/python3");
    let failure = || "新卡译文待补，原文可用".to_string();
    let mut proc = tokio::process::Command::new(python)
        .args(["-I", "-c", include_str!("translate.py")])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|_| failure())?;
    let output = tokio::time::timeout(Duration::from_secs(480), async {
        let mut input = proc.stdin.take().ok_or_else(failure)?;
        input
            .write_all(&serde_json::to_vec(&need).map_err(|_| failure())?)
            .await
            .map_err(|_| failure())?;
        drop(input);
        proc.wait_with_output().await.map_err(|_| failure())
    })
    .await
    .map_err(|_| failure())??;
    if !output.status.success() {
        return Err(failure());
    }
    let tr: BTreeMap<String, String> =
        serde_json::from_slice(&output.stdout).map_err(|_| failure())?;
    let mut missing = false;
    for (id, row) in rows.iter_mut() {
        if bundled(id) || row["zh"].is_array() {
            continue;
        }
        for (k, target) in [("name", "cn"), ("tag", "tagsZh"), ("set", "pack")] {
            if let Some(s) = row[k].as_str().and_then(|s| tr.get(s)) {
                row[target] = json!(s);
            }
        }
        let zh: Option<Vec<_>> = row["lines"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| tr.get(s.as_str()?))
            .collect();
        if let Some(zh) = zh.filter(|_| row["cn"].is_string()) {
            row["zh"] = json!(zh);
            row["note"] = json!("新卡 · 本机译稿 · 待校对");
        } else {
            missing = true
        }
    }
    if missing {
        return Err(failure());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_seed_only() {
        assert!(bundled("jp3182"));
        assert!(bundled("en2284"));
        assert!(!bundled("jp1000000"));
    }
    #[tokio::test]
    #[ignore = "requires local MLX translation runtime"]
    async fn smoke() {
        let root = std::path::PathBuf::from(std::env::var("HOLO_GAME_FIXTURES").unwrap());
        let mut rows = BTreeMap::from([(
            "jp1000000".into(),
            json!({"name":"テスト","lines":["自分のデッキをシャッフルする。"]}),
        )]);
        translate(&root, &mut rows).await.unwrap();
        assert!(rows["jp1000000"]["zh"][0].as_str().unwrap().contains('洗'));
    }
}
