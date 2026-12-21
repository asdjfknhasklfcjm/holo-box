use super::*;
use crate::media::image_format;
use reqwest::Client;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

const PIXIV: &str = "https://www.pixiv.net/";
static HTTP: LazyLock<Result<Client>> = LazyLock::new(|| {
    Client::builder()
        .user_agent(crate::YOUTUBE_WEB_AGENT)
        .redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(6))
        .timeout(Duration::from_secs(22))
        .build()
        .map_err(error)
});
static WRITES: AtomicUsize = AtomicUsize::new(0);
static FETCHES: LazyLock<tokio::sync::Semaphore> = LazyLock::new(|| tokio::sync::Semaphore::new(5));
fn lookup(db: &Connection, id: &str, page: usize) -> Result<Work> {
    if !id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b':') || id.len() > 55 {
        return Err("画作编号无效".into());
    }
    let raw: String = db
        .query_row("SELECT data FROM art_cache WHERE id=?1", [id], |r| r.get(0))
        .map_err(|_| "画作已更新，请重新打开")?;
    let w: Work = serde_json::from_str(&raw).map_err(error)?;
    if page >= w.pages || w.id != id || w.images.is_empty() {
        return Err("没有这一页".into());
    }
    Ok(w)
}
async fn image(client: &Client, url: &str) -> Result<Vec<u8>> {
    if !sources::valid_image(url) {
        return Err("图片地址无效".into());
    }
    let mut request = client.get(url);
    if url.starts_with("https://i.pximg.net/") {
        request = request.header("Referer", PIXIV);
    }
    let mut response = request
        .send()
        .await
        .map_err(|_| "图片请求失败")?
        .error_for_status()
        .map_err(|_| "图片暂不可用")?;
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| "图片传输中断")? {
        if body.len() + chunk.len() > 40 * 1024 * 1024 {
            return Err("单张画作超过 40 MB".into());
        }
        body.extend_from_slice(&chunk);
    }
    image_format(&body).ok_or("图片格式不支持")?;
    Ok(body)
}
// Use the published full-size file URL, never guess a Pixiv original extension.
async fn original(client: &Client, w: &Work, page: usize) -> Option<String> {
    let (_, id) = w.id.split_once(':')?;
    let url = match w.source.as_str() {
        "pixiv" => {
            let body = crate::download_body(
                client
                    .get(format!("{PIXIV}ajax/illust/{id}/pages"))
                    .header("Referer", PIXIV)
                    .timeout(Duration::from_secs(7)),
            )
            .await
            .ok()?;
            let d: Value = serde_json::from_slice(&body).ok()?;
            let link = d["body"][page]["urls"]["original"].as_str()?;
            if !link.contains(&format!("/{id}_p{page}.")) {
                return None;
            }
            link.to_owned()
        }
        "x" => {
            let author = w.author.strip_prefix('@')?;
            if !author
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_')
            {
                return None;
            }
            let body = crate::download_body(
                client
                    .get(format!("https://api.fxtwitter.com/{author}/status/{id}"))
                    .timeout(Duration::from_secs(6)),
            )
            .await
            .ok()?;
            let d: Value = serde_json::from_slice(&body).ok()?;
            let tweet = &d["tweet"];
            if tweet["id"] != id
                || tweet["possibly_sensitive"] != false
                || !tweet["author"]["screen_name"]
                    .as_str()?
                    .eq_ignore_ascii_case(author)
            {
                return None;
            }
            tweet["media"]["photos"][page]["url"].as_str()?.to_owned()
        }
        "misskey" => w.images.get(page)?.clone(),
        _ => return None,
    };
    sources::valid_image(&url).then_some(url)
}
fn preview(w: &Work, page: usize, large: bool) -> Option<String> {
    if w.source != "pixiv" {
        return w.images.get(page).cloned();
    }
    let image = w.images.first()?;
    let (_, base) = image
        .split_once("/img-master/")
        .or_else(|| image.split_once("/custom-thumb/"))?;
    let (stem, _) = base.split_once("_p0_")?;
    let prefix = if large { "" } else { "c/540x540_70/" };
    Some(format!(
        "https://i.pximg.net/{prefix}img-master/{stem}_p{page}_master1200.jpg"
    ))
}
fn trim_cache(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|e| {
            let meta = e.metadata().ok()?;
            (meta.is_file() && e.file_name().to_str()?.ends_with(".img")).then_some((
                meta.modified().ok()?,
                e.path(),
                meta.len(),
            ))
        })
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut used = 0;
    for (_, path, size) in files {
        used += size;
        if used > 256 * 1024 * 1024 {
            let _ = std::fs::remove_file(path);
        }
    }
}
async fn store(dir: &Path, path: &Path, body: &[u8]) {
    if tokio::fs::create_dir_all(dir).await.is_err() {
        return;
    }
    let count = WRITES.fetch_add(1, Ordering::Relaxed);
    let tmp = path.with_extension(format!("{count}.part"));
    if tokio::fs::write(&tmp, body).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, path).await;
    }
    let _ = tokio::fs::remove_file(tmp).await;
    if count.is_multiple_of(12) || body.len() > 4_000_000 {
        let d = dir.to_owned();
        let _ = tokio::task::spawn_blocking(move || trim_cache(&d)).await;
    }
}
async fn load(app: &App, w: &Work, page: usize, full: bool) -> Result<(Vec<u8>, bool)> {
    let dir = app.data_dir.join("art-cache");
    let cache = |label: &str| dir.join(format!("{}-{page}-{label}.img", w.id.replace(':', "-")));
    let target = cache(if full { "full" } else { "thumb" });
    if let Ok(body) = tokio::fs::read(&target).await {
        if image_format(&body).is_some() {
            return Ok((body, full));
        }
    }
    let _limit = FETCHES.acquire().await.map_err(error)?;
    let client = HTTP.as_ref().map_err(Clone::clone)?;
    if full {
        if let Some(url) = original(client, w, page).await {
            if let Ok(bytes) = image(client, &url).await {
                store(&dir, &target, &bytes).await;
                return Ok((bytes, true));
            }
        }
        if let Ok(body) = tokio::fs::read(cache("preview")).await {
            if image_format(&body).is_some() {
                return Ok((body, false));
            }
        }
    }
    let mut urls = vec![];
    if let Some(url) = preview(w, page, full) {
        urls.push(url);
    }
    if w.source == "pixiv" && !full {
        if let Some(url) = preview(w, page, true) {
            urls.push(url);
        }
    }
    if page == 0 && !full && !urls.contains(&w.images[0]) {
        urls.push(w.images[0].clone());
    }
    for url in urls {
        if let Ok(bytes) = image(client, &url).await {
            let dest = if full { cache("preview") } else { target };
            store(&dir, &dest, &bytes).await;
            return Ok((bytes, false));
        }
    }
    if full {
        if let Ok(bytes) = tokio::fs::read(cache("thumb")).await {
            if image_format(&bytes).is_some() {
                return Ok((bytes, false));
            }
        }
    }
    Err("画作暂时无法加载，可重试或查看原帖".into())
}
#[tauri::command]
pub async fn art_image(
    app: State<'_, Arc<App>>,
    id: String,
    page: usize,
    full: bool,
) -> Result<tauri::ipc::Response> {
    let work = lookup(&*app.db()?, &id, page)?;
    let (bytes, _) = load(&app, &work, page, full).await?;
    Ok(tauri::ipc::Response::new(bytes))
}
#[derive(Serialize)]
pub struct SavedImage {
    path: PathBuf,
    original: bool,
}
#[tauri::command]
pub async fn download_art(app: State<'_, Arc<App>>, id: String, page: usize) -> Result<SavedImage> {
    let w = lookup(&*app.db()?, &id, page)?;
    let (bytes, original) = load(&app, &w, page, true).await?;
    let stem = format!(
        "{}_{}_p{}{}",
        w.author,
        w.id.replace(':', "_"),
        page + 1,
        if original { "" } else { crate::locale::current().pick(["_预览","_預覽","_preview","_プレビュー"]) }
    );
    let path = crate::media::save_artwork(&*app.db()?, &stem, &bytes)?;
    Ok(SavedImage { path, original })
}

#[cfg(test)]
mod integration {
    use super::*;
    #[test]
    #[ignore = "reads public sources into an isolated local database copy"]
    fn preview_gallery() {
        let dir = PathBuf::from(std::env::var("HOLOBOX_ART_QA").unwrap());
        assert!(dir.starts_with("/tmp") && dir.join("qa-only").is_file());
        let app = App::open(dir.clone(), None).unwrap();
        let client = crate::http_client().unwrap();
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                crate::lost::check(&app, &client).await.unwrap();
                let snap = crate::local_snapshot(&app).unwrap();
                println!("{} archived", snap.lost.len());
                std::fs::write(
                    dir.join("lost.json"),
                    serde_json::to_vec(&snap.lost).unwrap(),
                )
                .unwrap();
                for _ in 0..12 {
                    if !harvest(&app, &client).await.unwrap() {
                        break;
                    }
                    let g = feed(&app.db().unwrap(), &app.members).unwrap();
                    println!("{} unique works", g.works.len());
                    std::fs::write(dir.join("gallery.json"), serde_json::to_vec(&g).unwrap())
                        .unwrap();
                    tokio::time::sleep(Duration::from_millis(1200)).await;
                }
                let g = feed(&app.db().unwrap(), &app.members).unwrap();
                cache(&mut app.db().unwrap(), &g).unwrap();
                assert_eq!(
                    cached(&app.db().unwrap()).unwrap().works.len(),
                    g.works.len()
                );
                crate::workspace::set_config(
                    &app.db().unwrap(),
                    "download_settings",
                    &serde_json::json!({"folder":dir,"mode":"video"}),
                )
                .unwrap();
                for source in sources::PLATFORMS {
                    let items: Vec<_> = g.works.iter().filter(|w| w.source == source).collect();
                    println!("{source} · {} works", items.len());
                    if let Some(work) = items.first() {
                        let w = lookup(&app.db().unwrap(), &work.id, 0).unwrap();
                        let thumb = load(&app, &w, 0, false).await;
                        println!("{source} thumb {:?}", thumb.map(|p| p.0.len()));
                        let full = load(&app, &w, 0, true).await;
                        if let Ok((bytes, original)) = full {
                            println!("{source} full {} bytes original={original}", bytes.len());
                            let path =
                                crate::media::save_artwork(&app.db().unwrap(), source, &bytes)
                                    .unwrap();
                            assert!(path.starts_with(dir.canonicalize().unwrap()));
                            assert_eq!(std::fs::read(path).unwrap(), bytes);
                        } else {
                            println!("full: {:?}", full.err());
                        }
                    }
                }
                for tag in ["リオナート", "すくすく枢"] {
                    let works = sources::search(&client, "x", tag, 1).await;
                    println!("X #{tag} {:?}", works.map(|v| v.len()));
                }
            })
    }
    #[test]
    #[ignore = "uses a captured gallery response and writes only inside the isolated test directory"]
    fn gallery_round_trip() {
        let dir = PathBuf::from(std::env::var("HOLOBOX_ART_QA").unwrap());
        assert!(dir.starts_with("/tmp") && dir.join("qa-only").is_file());
        let g: Gallery =
            serde_json::from_slice(&std::fs::read(dir.join("gallery.json")).unwrap()).unwrap();
        let app = App::open(dir.clone(), None).unwrap();
        cache(&mut app.db().unwrap(), &g).unwrap();
        crate::workspace::set_config(
            &app.db().unwrap(),
            "download_settings",
            &serde_json::json!({"folder":dir,"mode":"video"}),
        )
        .unwrap();
        let again = cached(&app.db().unwrap()).unwrap();
        assert_eq!(g.works.len(), again.works.len());
        assert!(!again.connected);
        assert!(lookup(&app.db().unwrap(), "unlisted", 0).is_err());
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                for (source, page) in [
                    ("x", 0),
                    ("pixiv", 0),
                    ("misskey", 0),
                    ("pixiv", 1),
                    ("x", 1),
                ] {
                    let w = g
                        .works
                        .iter()
                        .find(|w| {
                            w.source == source
                                && w.pages > page
                                && (source != "pixiv"
                                    || page != 0
                                    || w.images[0].contains("/custom-thumb/"))
                        })
                        .unwrap();
                    let copy = lookup(&app.db().unwrap(), &w.id, page).unwrap();
                    assert!(lookup(&app.db().unwrap(), &w.id, w.pages).is_err());
                    let (thumb, _) = load(&app, &copy, page, false).await.unwrap();
                    let (body, original) = load(&app, &copy, page, true).await.unwrap();
                    let (reread, _) = load(&app, &copy, page, true).await.unwrap();
                    assert_eq!(body.len(), reread.len());
                    let name = format!("{}-p{}", source, page);
                    let path =
                        crate::media::save_artwork(&app.db().unwrap(), &name, &body).unwrap();
                    let duplicate =
                        crate::media::save_artwork(&app.db().unwrap(), &name, &body).unwrap();
                    assert_ne!(path, duplicate);
                    assert_eq!(std::fs::read(path).unwrap(), body);
                    println!(
                        "{name} thumb={} full={} original={original}",
                        thumb.len(),
                        body.len()
                    );
                }
            })
    }
}
