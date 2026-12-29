//! Opt-in device link. The collector stays loopback-only. No service discovery,
//! remote control, application downloads or generic database queries on this port.
mod data;
#[cfg(test)]
mod tests;
mod wire;
use crate::{
    backup,
    model::now,
    workspace::{config, error, set_config},
    App,
};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD as B64, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, net::Ipv4Addr, sync::Arc, time::Duration};
#[cfg(desktop)]
use tokio::{io::AsyncReadExt, net::TcpListener};
use tokio::{io::AsyncWriteExt, net::TcpStream, time::timeout};

type Result<T> = std::result::Result<T, String>;
const LINK: &str = "lan_link_v1";
const PORT: u16 = 17685;
const WAIT: Duration = Duration::from_secs(35);

#[derive(Default)]
pub struct Runtime {
    command: tokio::sync::Mutex<()>,
    #[cfg(desktop)]
    invite: std::sync::Mutex<Option<(std::time::Instant, [u8; 32])>>,
    #[cfg(desktop)]
    server: tokio::sync::Mutex<Option<(String, tokio::task::JoinHandle<()>)>>,
}
#[derive(Serialize, Deserialize, Clone)]
struct Peer {
    id: String,
    key: [u8; 32],
    os: String,
    at: i64,
    #[serde(default)]
    shared_conflicts: usize,
}
#[derive(Serialize, Deserialize, Default)]
struct Link {
    ip: String,
    client: Option<Peer>,
    peers: Vec<Peer>,
    at: i64,
    prefer: bool,
    conflicts: usize,
}
impl Link {
    fn host(&self) -> bool {
        !self.ip.is_empty() && self.client.is_none()
    }
}

#[cfg(desktop)]
fn secret_key() -> Result<[u8; 32]> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(error)?;
    Ok(key)
}
fn ip(input: &str) -> Result<Ipv4Addr> {
    input
        .parse::<Ipv4Addr>()
        .ok()
        .filter(|a| a.is_private())
        .ok_or_else(|| "address".into())
}
fn addresses() -> Vec<String> {
    #[cfg(desktop)]
    {
        let mut ips: Vec<_> = if_addrs::get_if_addrs()
            .unwrap_or_default()
            .into_iter()
            .filter_map(|i| match i.ip() {
                std::net::IpAddr::V4(v) if v.is_private() => Some(v.to_string()),
                _ => None,
            })
            .collect();
        ips.sort_by_key(|i| !i.starts_with("192.168."));
        ips.dedup();
        ips
    }
    #[cfg(not(desktop))]
    {
        Vec::new()
    }
}
fn code(text: &str) -> Result<(Ipv4Addr, [u8; 32])> {
    // Some scanners and pasteboards treat HB1 as a URL scheme and lowercase it.
    // Only the marker is case-insensitive. Never change the key's alphabet/case.
    if text.len() > 512 {
        return Err("code".into());
    }
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace() && !matches!(c, '\u{feff}' | '\u{200b}'))
        .collect();
    let (marker, rest) = compact.split_once(':').ok_or("code")?;
    if !marker.eq_ignore_ascii_case("HB1") {
        return Err("code".into());
    }
    let (addr, key) = rest.split_once(':').ok_or("code")?;
    if key.len() != 43 {
        return Err("code".into());
    }
    Ok((
        ip(addr)?,
        B64.decode(key)
            .map_err(|_| "code")?
            .try_into()
            .map_err(|_| "code")?,
    ))
}

// Scanning alone must not connect to a host. Only return a valid Holo Box
// invitation to the pairing screen, where the user confirms the address.
#[cfg(target_os = "ios")]
#[tauri::command]
pub async fn scan_link_code(gui: tauri::AppHandle) -> Result<String> {
    let result = tauri_plugin_holo_portable::call(&gui, "scanLinkCode", json!({}))
        .await
        .map_err(|_| "camera")?;
    match result["state"].as_str() {
        Some("cancel") => Ok(String::new()),
        Some("denied") => Err("camera_permission".into()),
        Some("scanned") => {
            let (addr, key) = code(result["code"].as_str().ok_or("code")?)?;
            Ok(format!("HB1:{addr}:{}", B64.encode(key)))
        }
        _ => Err("camera".into()),
    }
}
fn prepare(app: &App, prefs: &Value) -> Result<()> {
    let _db = app.db()?;
    let _lock = backup::lock(&app.data_dir)?;
    if backup::pending(&_db)?.is_some() {
        return Err("restore".into());
    }
    backup::snapshot(
        &app.data_dir,
        &backup::origin(app)?,
        "设备互联前自动备份",
        prefs,
    )?;
    Ok(())
}
// A sync cursor and the corresponding edits must always be in ONE WAL commit.
// On a desktop with a collector, the second scope commits independently and
// can be retried without repeating or losing changes from the first scope.
fn transact<T>(
    app: &App,
    scope: data::Scope,
    op: impl FnOnce(&rusqlite::Connection) -> Result<T>,
) -> Result<T> {
    let _lock = backup::lock(&app.data_dir)?;
    let path = if scope == data::Scope::Shared {
        backup::origin(app)?
    } else {
        app.data_dir.join("holo-box.sqlite3")
    };
    let mut db = backup::open_existing(&path)?;
    let tx = db
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .map_err(error)?;
    let value = op(&tx)?;
    tx.commit().map_err(error)?;
    Ok(value)
}
fn check(app: &App) -> Result<Link> {
    let db = app.db()?;
    if backup::pending(&db)?.is_some() {
        return Err("restore".into());
    }
    config(&db, LINK)
}
async fn channel(address: Ipv4Addr, id: &str, key: &[u8; 32]) -> Result<wire::Channel> {
    let mut socket = timeout(Duration::from_secs(6), TcpStream::connect((address, PORT)))
        .await
        .map_err(|_| "offline")?
        .map_err(|_| "offline")?;
    socket.write_all(id.as_bytes()).await.map_err(error)?;
    wire::Channel::connect(socket, key, true).await
}

#[cfg(desktop)]
fn ticket(app: &App, id: &str) -> Result<[u8; 32]> {
    let link = check(app)?;
    if !link.host() {
        return Err("off".into());
    }
    if id == "0000000000000000" {
        let slot = app.lan.invite.lock().map_err(error)?;
        return slot
            .as_ref()
            .filter(|(at, _)| at.elapsed() < Duration::from_secs(300))
            .map(|v| v.1)
            .ok_or_else(|| "expired".into());
    }
    link.peers
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.key)
        .ok_or_else(|| "revoked".into())
}
#[cfg(desktop)]
async fn handle(app: Arc<App>, mut socket: TcpStream) -> Result<()> {
    let mut raw = [0; 16];
    socket.read_exact(&mut raw).await.map_err(error)?;
    let id = std::str::from_utf8(&raw).map_err(error)?;
    let key = ticket(&app, id)?;
    let mut io = wire::Channel::connect(socket, &key, false).await?;
    if id == "0000000000000000" {
        let os: String = io.read().await?;
        if !matches!(os.as_str(), "ios" | "android" | "windows" | "macos") {
            return Err("device".into());
        }
        let peer = Peer {
            id: format!("{:016x}", getrandom::u64().map_err(error)? | 1),
            key: secret_key()?,
            os,
            at: now(),
            shared_conflicts: 0,
        };
        {
            let db = app.db()?;
            let mut slot = app.lan.invite.lock().map_err(error)?;
            if !slot
                .as_ref()
                .is_some_and(|(at, k)| *k == key && at.elapsed() < Duration::from_secs(300))
            {
                return Err("expired".into());
            }
            let mut link: Link = config(&db, LINK)?;
            if !link.host() || link.peers.len() >= 16 {
                return Err("full".into());
            }
            link.peers.push(peer.clone());
            set_config(&db, LINK, &link)?;
            *slot = None;
        }
        return io.write(&peer).await;
    }
    let request: data::Push = io.read().await?;
    let answer = {
        let db = app.db()?;
        let mut link: Link = config(&db, LINK)?;
        if backup::pending(&db)?.is_some() || !link.host() {
            return Err("off".into());
        }
        let peer = link
            .peers
            .iter_mut()
            .find(|p| p.id == id && p.key == key)
            .ok_or("revoked")?;
        let scope = request.scope;
        let answer = transact(&app, scope, |db| data::merge(db, request, &app.members))?;
        peer.at = now();
        link.at = peer.at;
        // A sync uses two connections. Keep the first count per device so
        // another phone's request cannot be added to this phone's total.
        link.conflicts = match scope {
            data::Scope::Shared => {
                peer.shared_conflicts = answer.conflicts;
                answer.conflicts
            }
            data::Scope::Personal => std::mem::take(&mut peer.shared_conflicts) + answer.conflicts,
        };
        set_config(&db, LINK, &link)?;
        answer
    };
    app.wake.notify_one();
    app.gallery_wake.notify_one();
    io.write(&answer).await
}
#[cfg(desktop)]
async fn listen(app: &Arc<App>, address: &str) -> Result<()> {
    let mut task = app.lan.server.lock().await;
    if task
        .as_ref()
        .is_some_and(|(old, t)| old == address && !t.is_finished())
    {
        return Ok(());
    }
    if let Some((_, old)) = task.take() {
        old.abort();
        let _ = old.await;
    }
    if address.is_empty() {
        return Ok(());
    }
    let host = ip(address)?;
    let listener = TcpListener::bind((host, PORT)).await.map_err(|_| "bind")?;
    let weak = Arc::downgrade(app);
    let job = tokio::spawn(async move {
        let limit = Arc::new(tokio::sync::Semaphore::new(4));
        while let Ok((stream, addr)) = listener.accept().await {
            if !matches!(addr.ip(),std::net::IpAddr::V4(v) if v.is_private() && v!=host) {
                continue;
            }
            let Ok(permit) = limit.clone().try_acquire_owned() else {
                continue;
            };
            let Some(owner) = weak.upgrade() else { break };
            tokio::spawn(async move {
                let _slot = permit;
                let _ = timeout(WAIT, handle(owner, stream)).await;
            });
        }
    });
    *task = Some((address.into(), job));
    Ok(())
}
async fn sync(app: &App, link: &Link, peer: &Peer) -> Result<usize> {
    let mut conflicts = 0;
    for scope in [data::Scope::Shared, data::Scope::Personal] {
        let request = transact(app, scope, |db| {
            data::push(db, scope, &peer.id, link.prefer)
        })?;
        let mut io = channel(ip(&link.ip)?, &peer.id, &peer.key).await?;
        io.write(&request).await?;
        let answer: data::Pull = io.read().await?;
        conflicts += answer.conflicts;
        let db = app.db()?;
        if !config::<Link>(&db, LINK)?
            .client
            .is_some_and(|p| p.id == peer.id)
        {
            return Err("changed".into());
        }
        transact(app, scope, |db| {
            data::accept(db, &peer.id, &request, answer, &app.members)
        })?;
    }
    app.wake.notify_one();
    app.gallery_wake.notify_one();
    Ok(conflicts)
}
#[cfg(desktop)]
fn qr(code: &str) -> Result<Vec<String>> {
    let qr = qrcode::QrCode::new(code).map_err(error)?;
    Ok(qr
        .to_colors()
        .chunks(qr.width())
        .map(|line| {
            line.iter()
                .map(|c| if *c == qrcode::Color::Dark { '1' } else { '0' })
                .collect()
        })
        .collect())
}
async fn control(
    app: Arc<App>,
    action: &str,
    input: &str,
    prefs: Value,
    prefer: bool,
) -> Result<Value> {
    let _serial = app.lan.command.lock().await;
    let mut link = check(&app)?;
    let mut extra = json!(null);
    match action {
        "status" | "tick" | "sync" => {}
        "leave" => {
            link = Link::default();
            set_config(&*app.db()?, LINK, &link)?;
            #[cfg(desktop)]
            {
                *app.lan.invite.lock().map_err(error)? = None;
            }
        }
        #[cfg(desktop)]
        "host" if link.client.is_none() => {
            if !addresses().iter().any(|s| s == input) {
                return Err("address".into());
            }
            if !link.host() {
                prepare(&app, &prefs)?;
            }
            listen(&app, input).await?;
            let mut db = app.db()?;
            let tx = db.transaction().map_err(error)?;
            if !link.host() {
                data::ui(&tx, &prefs, true)?;
            }
            link.ip = input.to_owned();
            set_config(&tx, LINK, &link)?;
            tx.commit().map_err(error)?;
        }
        #[cfg(desktop)]
        "invite" if link.host() => {
            let secret: [u8; 32] = secret_key()?;
            let pass = format!("HB1:{}:{}", link.ip, B64.encode(secret));
            extra = json!({"code":pass,"qr":qr(&pass)?,"expires":now()+300});
            *app.lan.invite.lock().map_err(error)? = Some((std::time::Instant::now(), secret));
        }
        #[cfg(desktop)]
        "cancel" if link.host() => {
            *app.lan.invite.lock().map_err(error)? = None;
        }
        #[cfg(desktop)]
        "revoke" if link.host() => {
            let db = app.db()?;
            link = config(&db, LINK)?;
            link.peers.retain(|p| p.id != input);
            set_config(&db, LINK, &link)?;
        }
        "join" if link.ip.is_empty() => {
            let (address, secret) = code(input)?;
            prepare(&app, &prefs)?;
            let peer: Peer = timeout(Duration::from_secs(18), async {
                let mut io = channel(address, "0000000000000000", &secret).await?;
                io.write(&std::env::consts::OS).await?;
                io.read().await
            })
            .await
            .map_err(|_| "offline")?
            .map_err(|_| "pair")?;
            if peer.id.len() != 16 || !peer.id.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err("pair".into());
            }
            link.ip = address.to_string();
            link.client = Some(peer);
            link.prefer = prefer;
            let mut db = app.db()?;
            let tx = db.transaction().map_err(error)?;
            data::ui(&tx, &prefs, true)?;
            set_config(&tx, LINK, &link)?;
            tx.commit().map_err(error)?;
        }
        "address" if link.client.is_some() => {
            link.ip = ip(input)?.to_string();
            set_config(&*app.db()?, LINK, &link)?;
        }
        _ => return Err("command".into()),
    }
    let mut issue = "";
    #[cfg(desktop)]
    if listen(&app, if link.host() { &link.ip } else { "" })
        .await
        .is_err()
    {
        issue = "bind"
    }
    let mut ui = data::Records::new();
    if !link.ip.is_empty() {
        let mut db = app.db()?;
        let tx = db.transaction().map_err(error)?;
        ui = data::ui(&tx, &prefs, false)?;
        tx.commit().map_err(error)?;
    }
    if let Some(peer) = link
        .client
        .as_ref()
        .filter(|_| matches!(action, "join" | "sync" | "address"))
    {
        match timeout(WAIT, sync(&app, &link, peer)).await {
            Ok(Ok(n)) => {
                let db = app.db()?;
                if config::<Link>(&db, LINK)?.client.is_none() {
                    return Err("changed".into());
                }
                link.at = now();
                link.prefer = false;
                link.conflicts = n;
                set_config(&db, LINK, &link)?;
                ui = config(&db, "lan_ui")?;
            }
            _ => issue = "offline",
        }
    }
    let link = check(&app)?;
    let devices = link
        .peers
        .iter()
        .map(|p| json!({"id":p.id,"os":p.os,"at":p.at}))
        .collect::<Vec<_>>();
    #[cfg(desktop)]
    let pending = app
        .lan
        .invite
        .lock()
        .map_err(error)?
        .as_ref()
        .is_some_and(|(t, _)| t.elapsed() < Duration::from_secs(300));
    #[cfg(not(desktop))]
    let pending = false;
    Ok(
        json!({"role":if link.host(){"host"}else if link.client.is_some(){"client"}else{"off"},
        "ip":link.ip,"peers":devices,"extra":extra,"pending":pending,"addresses":if action=="tick"{Vec::new()}else{addresses()},
        "at":link.at,"issue":issue,"ui":ui,"conflicts":link.conflicts}),
    )
}

#[tauri::command]
pub async fn devices(
    gui: tauri::AppHandle,
    app: tauri::State<'_, Arc<App>>,
    action: String,
    input: Option<String>,
    prefs: Value,
    prefer: Option<bool>,
) -> Result<Value> {
    #[cfg(not(target_os = "android"))]
    let _ = gui;
    #[cfg(target_os = "android")]
    if matches!(action.as_str(), "join" | "sync" | "address") {
        if action == "join" {
            code(input.as_deref().unwrap_or_default())?;
        }
        let prompt = action == "join" || (action == "sync" && input.as_deref() == Some("user"));
        let access =
            tauri_plugin_holo_portable::call(&gui, "localNetwork", json!({"request":prompt}))
                .await
                .map_err(|_| "permission".to_string())?;
        if access["ok"] != true {
            return Err("permission".into());
        }
    }
    control(
        app.inner().clone(),
        &action,
        input.as_deref().unwrap_or(""),
        prefs,
        prefer.unwrap_or(false),
    )
    .await
    .map_err(|e| match e.as_str() {
        "address" | "code" | "pair" | "offline" | "bind" | "changed" => e,
        _ => "storage".into(),
    })
}
