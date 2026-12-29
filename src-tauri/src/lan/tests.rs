use super::*;
use crate::{
    model::{Member, Source},
    store,
};
use data::Scope::{Personal, Shared};
use std::path::PathBuf;

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn empty() -> (Scratch, Arc<App>) {
    let path = std::env::temp_dir().join(format!("hb-devices-{}", getrandom::u64().unwrap()));
    let app = Arc::new(App::open(path.clone(), None).unwrap());
    (Scratch(path), app)
}
fn cycle(host: &App, client: &App, domain: data::Scope, prefer: bool) -> usize {
    let push = transact(client, domain, |db| data::push(db, domain, "test", prefer)).unwrap();
    let copy = serde_json::from_slice(&serde_json::to_vec(&push).unwrap()).unwrap();
    let pull = transact(host, domain, |db| data::merge(db, copy, &host.members)).unwrap();
    let n = pull.conflicts;
    transact(client, domain, |db| {
        data::accept(db, "test", &push, pull, &client.members)
    })
    .unwrap();
    n
}

fn subtitles(member: &str) -> Source {
    Source::new(
        "biliVideo",
        Some(member.into()),
        "字幕组",
        "9876543210",
        "fan",
    )
}
fn seed_source(app: &App, source: &Source) {
    app.db()
        .unwrap()
        .execute(
            "INSERT OR REPLACE INTO sources VALUES(?1,?2)",
            rusqlite::params![source.id, json!(source).to_string()],
        )
        .unwrap();
}
fn subscription(app: &App) -> Source {
    store::sources(&app.db().unwrap())
        .unwrap()
        .into_iter()
        .find(|s| s.id == "biliVideo:9876543210")
        .unwrap()
}

#[test]
fn subtitle_source_conflict_respects_pairing_choice_and_local_poll_state() {
    for prefer_phone in [false, true] {
        let (_a, host) = empty();
        let (_b, phone) = empty();
        let mut mac = subtitles("shirakami-fubuki");
        mac.manual = true;
        mac.last_success = Some(123);
        mac.publisher = Some("本机发布者".into());
        let mut mobile = subtitles("sakuramiko");
        mobile.label = "另一端的昵称".into();
        mobile.failures = 3;
        mobile.next_poll = 123456;
        mobile.last_attempt = Some(789);
        mobile.error = Some("本机错误".into());
        seed_source(&host, &mac);
        seed_source(&phone, &mobile);
        assert_eq!(
            cycle(&host, &phone, Shared, prefer_phone),
            usize::from(!prefer_phone)
        );
        if prefer_phone {
            mac.member_id.clone_from(&mobile.member_id);
        } else {
            mobile.member_id.clone_from(&mac.member_id);
        }
        assert_eq!(json!(subscription(&host)), json!(mac));
        assert_eq!(json!(subscription(&phone)), json!(mobile));
        assert_eq!(cycle(&host, &phone, Shared, false), 0);
    }
}
#[test]
fn subtitle_changes_reconcile_roles_unlink_and_reject_inflight_edits() {
    let (_a, host) = empty();
    let (_b, phone) = empty();
    let mut source = subtitles("shirakami-fubuki");
    source.manual = true;
    seed_source(&host, &source);
    assert_eq!(cycle(&host, &phone, Shared, false), 0);
    assert!(!subscription(&phone).manual);

    source.role = "creator".into();
    seed_source(&phone, &source);
    assert_eq!(cycle(&host, &phone, Shared, false), 0);
    assert_eq!(subscription(&host).role, "creator");

    let sent = data::push(&phone.db().unwrap(), Shared, "test", false).unwrap();
    let copy = serde_json::from_value(json!(sent)).unwrap();
    let reply = transact(&host, Shared, |db| data::merge(db, copy, &host.members)).unwrap();
    source.member_id = None;
    seed_source(&phone, &source);
    let result = transact(&phone, Shared, |db| {
        data::accept(db, "test", &sent, reply, &phone.members)
    });
    assert_eq!(result.unwrap_err(), "changed");
    assert_eq!(cycle(&host, &phone, Shared, false), 0);
    assert!(subscription(&host).member_id.is_none());

    // Two concurrent edits after pairing always use the host, even if
    // the initial preference was to keep the phone settings.
    seed_source(&phone, &subtitles("sakuramiko"));
    seed_source(&host, &subtitles("shirakami-fubuki"));
    assert_eq!(cycle(&host, &phone, Shared, true), 1);
    assert_eq!(
        subscription(&phone).member_id.as_deref(),
        Some("shirakami-fubuki")
    );
    assert_eq!(cycle(&host, &phone, Shared, false), 0);
}

#[test]
fn legacy_switch_only_peer_and_upgrade_preserve_local_choices() {
    let (_a, host) = empty();
    let (_b, phone) = empty();
    let mut mac = subtitles("shirakami-fubuki");
    let mobile = subtitles("sakuramiko");
    mac.enabled = false;
    seed_source(&host, &mac);
    seed_source(&phone, &mobile);
    let sent = data::push(&phone.db().unwrap(), Shared, "test", false).unwrap();
    let mut legacy = json!(sent);
    legacy.as_object_mut().unwrap().remove("bindings");
    let request = serde_json::from_value(legacy).unwrap();
    let reply = transact(&host, Shared, |db| data::merge(db, request, &host.members)).unwrap();
    let mut old_reply = json!(reply);
    old_reply.as_object_mut().unwrap().remove("sync_bindings");
    let reply = serde_json::from_value(old_reply).unwrap();
    transact(&phone, Shared, |db| {
        data::accept(db, "test", &sent, reply, &phone.members)
    })
    .unwrap();
    assert!(!subscription(&phone).enabled);
    assert_eq!(subscription(&phone).member_id, mobile.member_id);
    assert_eq!(subscription(&host).member_id, mac.member_id);
    // Both devices upgrade. A shared boolean alone cannot prove agreement.
    assert_eq!(cycle(&host, &phone, Shared, false), 1);
    assert_eq!(subscription(&phone).member_id, mac.member_id);
    assert_eq!(cycle(&host, &phone, Shared, false), 0);
}

#[test]
fn refreshed_subtitle_post_drops_old_member_but_keeps_bookmark() {
    let (_a, host) = empty();
    let (_b, phone) = empty();
    seed_source(&host, &subtitles("shirakami-fubuki"));
    seed_source(&phone, &subtitles("sakuramiko"));
    let record = |source: &Source| {
        let mut db = phone.db().unwrap();
        let settings = store::settings(&db).unwrap();
        let item = serde_json::from_value(json!({
            "id":"bilibili:BV1test12345","platform":"bilibili","kind":"video",
            "memberIds":[source.member_id],"title":"字幕组投稿","summary":"",
            "url":"https://www.bilibili.com/video/BV1test12345",
            "publisher":source.label,"role":source.role,"publishedAt":1,"receivedAt":2
        }))
        .unwrap();
        store::record(
            &mut db,
            source,
            &settings,
            Ok(crate::provider::FeedResult {
                activities: vec![item],
                ..Default::default()
            }),
        )
        .unwrap();
    };
    let old = subscription(&phone);
    record(&old);
    store::set_bookmark(&phone.db().unwrap(), "bilibili:BV1test12345", true).unwrap();
    assert_eq!(cycle(&host, &phone, Shared, false), 1);
    record(&subscription(&phone));
    record(&old);
    let saved = store::bookmarks(&phone.db().unwrap()).unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].member_ids, ["shirakami-fubuki"]);
    assert_eq!(saved[0].received_at, 2);
}

fn book(app: &App, id: &str) {
    let item = json!({"id":id,"platform":"youtube","kind":"video","memberIds":[],"title":"sample","summary":"","url":"https://www.youtube.com/watch?v=abcdefghijk","publisher":"box","role":"official","publishedAt":1,"receivedAt":2});
    app.db()
        .unwrap()
        .execute(
            "INSERT INTO bookmarks VALUES (?1,?2)",
            rusqlite::params![id, item.to_string()],
        )
        .unwrap();
}
fn ids(app: &App) -> Vec<String> {
    let mut list: Vec<_> = store::bookmarks(&app.db().unwrap())
        .unwrap()
        .into_iter()
        .map(|a| a.id)
        .collect();
    list.sort();
    list
}
fn follow(app: &App, m: &Member) {
    let mut db = app.db().unwrap();
    let mut s = store::settings(&db).unwrap();
    s.favorites.push(m.id.clone());
    store::save_settings(&mut db, &s, &app.members).unwrap();
}
#[test]
fn fresh_merge_offline_adds_deletion_and_retries() {
    let (_a, a) = empty();
    let (_b, b) = empty();
    let (_c, c) = empty();
    follow(&a, &a.members[0]);
    book(&a, "first");
    cycle(&a, &b, Shared, false);
    assert_eq!(ids(&b), vec!["first"]);
    assert_eq!(
        store::settings(&b.db().unwrap()).unwrap().favorites,
        vec![a.members[0].id.clone()]
    );
    cycle(&a, &c, Shared, false);
    book(&a, "desktop");
    book(&b, "phone");
    book(&c, "other");
    store::set_bookmark(&b.db().unwrap(), "first", false).unwrap();
    cycle(&a, &b, Shared, false);
    cycle(&a, &c, Shared, false);
    cycle(&a, &b, Shared, false);
    assert_eq!(ids(&a), vec!["desktop", "other", "phone"]);
    assert_eq!(ids(&a), ids(&c));
    assert_eq!(ids(&a), ids(&b));
    let request = transact(&b, Shared, |db| data::push(db, Shared, "test", false)).unwrap();
    let copy = serde_json::from_slice(&serde_json::to_vec(&request).unwrap()).unwrap();
    let answer = transact(&a, Shared, |db| data::merge(db, copy, &a.members)).unwrap();
    book(&b, "during");
    assert!(transact(&b, Shared, |db| data::accept(
        db, "test", &request, answer, &b.members
    ))
    .is_err());
    cycle(&a, &b, Shared, false);
    assert!(ids(&a).contains(&"during".into()));
}
#[test]
fn preference_conflicts_and_private_paths() {
    let (_a, a) = empty();
    let (_b, b) = empty();
    let set = |app: &App, v: &str| {
        transact(app, Personal, |db| {
            data::ui(
                db,
                &json!({"holo-theme":v,"download_settings":"private","hb-history":"secret"}),
                false,
            )
        })
        .unwrap()
    };
    set(&a, "light");
    set(&b, "dark");
    cycle(&a, &b, Personal, true);
    let read = |app: &App| config::<Value>(&app.db().unwrap(), "lan_ui").unwrap();
    assert_eq!(read(&a)["holo-theme"], "dark");
    assert!(read(&a).get("download_settings").is_none());
    set(&a, "dark");
    set(&a, "system");
    set(&b, "light");
    assert_eq!(cycle(&a, &b, Personal, false), 1);
    assert_eq!(read(&b)["holo-theme"], "system");
    let msg = data::push(&b.db().unwrap(), Personal, "another", false).unwrap();
    let encoded = serde_json::to_string(&msg).unwrap();
    assert!(!encoded.contains("secret") && !encoded.contains("private"));
}
#[test]
fn rejects_public_addresses_and_bad_codes() {
    for host in [
        "127.0.0.1",
        "::1",
        "8.8.8.8",
        "localhost",
        "192.168.1.1:443",
        "169.254.1.1",
    ] {
        assert!(ip(host).is_err())
    }
    assert!(code("HB1:192.168.1.2:foo").is_err());
    let pass = format!("HB1:10.0.0.7:{}", B64.encode([0u8; 32]));
    assert_eq!(code(&pass).unwrap().1, [0; 32]);
}
#[test]
fn iphone_paste_preserves_the_entire_case_sensitive_secret() {
    let key: [u8; 32] = std::array::from_fn(|n| n as u8);
    let token = B64.encode(key);
    assert_ne!(token, token.to_lowercase());
    for prefix in ["hb1", "HB1", "hB1", "Hb1"] {
        let pasted = format!(
            "\u{feff}{prefix}:192.168.0.2:{}\r\n{}\u{200b} ",
            &token[..14],
            &token[14..]
        );
        let (addr, decoded) = code(&pasted).unwrap();
        assert_eq!(addr, Ipv4Addr::new(192, 168, 0, 2));
        assert_eq!(decoded, key);
    }
    for invalid in [
        format!("hb2:192.168.0.2:{token}"),
        format!("https://hb1:192.168.0.2:{token}"),
        format!("hb1:8.8.8.8:{token}"),
        format!("hb1:192.168.0.2:{}", &token[..42]),
        format!("hb1:192.168.0.2:{token}/"),
        format!("hb1:192.168.0.2:{token}{}", " ".repeat(512)),
    ] {
        assert!(code(&invalid).is_err());
    }
}
#[tokio::test]
async fn secure_loopback_pair_once_transfer_revoke() {
    let (_d, app) = empty();
    let mut state = Link {
        ip: "192.168.2.3".into(),
        ..Default::default()
    };
    set_config(&app.db().unwrap(), LINK, &state).unwrap();
    let secret = secret_key().unwrap();
    *app.lan.invite.lock().unwrap() = Some((std::time::Instant::now(), secret));
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let owner = app.clone();
    let task = tokio::spawn(async move {
        for _ in 0..5 {
            let (socket, _) = listener.accept().await.unwrap();
            let _ = handle(owner.clone(), socket).await;
        }
    });
    let connect = |id: String, key: [u8; 32]| async move {
        let mut s = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        s.write_all(id.as_bytes()).await.unwrap();
        wire::Channel::connect(s, &key, true).await
    };
    let pair = "0000000000000000".to_string();
    assert!(connect(pair.clone(), [1; 32]).await.is_err());
    let mut io = connect(pair.clone(), secret).await.unwrap();
    io.write(&"ios").await.unwrap();
    let peer: Peer = io.read().await.unwrap();
    assert!(connect(pair, secret).await.is_err());
    let (_c, c) = empty();
    book(&c, "from-phone");
    seed_source(&app, &subtitles("shirakami-fubuki"));
    seed_source(&c, &subtitles("sakuramiko"));
    let mut io = connect(peer.id.clone(), peer.key).await.unwrap();
    let msg = transact(&c, Shared, |db| data::push(db, Shared, &peer.id, false)).unwrap();
    io.write(&msg).await.unwrap();
    let reply: data::Pull = io.read().await.unwrap();
    assert_eq!(reply.conflicts, 1);
    let mut io = connect(peer.id.clone(), peer.key).await.unwrap();
    let personal = transact(&c, Personal, |db| data::push(db, Personal, &peer.id, false)).unwrap();
    io.write(&personal).await.unwrap();
    let reply: data::Pull = io.read().await.unwrap();
    assert_eq!(reply.conflicts, 0);
    task.await.unwrap();
    assert_eq!(check(&app).unwrap().conflicts, 1);
    assert_eq!(ids(&app), vec!["from-phone"]);
    state.peers.clear();
    set_config(&app.db().unwrap(), LINK, &state).unwrap();
    assert!(ticket(&app, &peer.id).is_err());
}

#[test]
#[ignore = "requires an explicitly supplied pair of read-only fixture databases"]
fn existing_profile_readonly() {
    let path = PathBuf::from(std::env::var_os("HB_TEST_LINK_FIXTURE").unwrap());
    let (_scratch, client) = empty();
    for (label, scope) in [("collector", Shared), ("desktop", Personal)] {
        let db = rusqlite::Connection::open_with_flags(
            path.join(format!("{label}.sqlite3")),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let incoming = data::push(&db, scope, "fresh", true).unwrap();
        let packet = serde_json::to_vec(&incoming).unwrap();
        let items = serde_json::from_slice::<Value>(&packet).unwrap();
        let keys = items["head"].as_object().unwrap();
        let count = |prefix: &str| keys.keys().filter(|k| k.starts_with(prefix)).count();
        println!(
            "{label} transfer {} bytes. Follows {}. Sources {}. Bookmarks {}. Art {}. Fan {}.",
            packet.len(),
            count("oshi/"),
            count("source/"),
            count("book/"),
            count("art/"),
            count("fan/")
        );
        transact(&client, scope, |db| {
            data::merge(db, incoming, &client.members)
        })
        .unwrap();
        let current =
            transact(&client, scope, |db| data::push(db, scope, "verify", false)).unwrap();
        let check = serde_json::to_value(&current).unwrap();
        for (k, hash) in keys {
            assert!(
                check["head"].get(k) == Some(hash),
                "missing or different {}",
                k.split('/').next().unwrap()
            );
        }
        let second = transact(&client, scope, |db| {
            data::merge(
                db,
                serde_json::from_slice(&packet).unwrap(),
                &client.members,
            )
        })
        .unwrap();
        assert_eq!(second.conflicts, 0);
    }
}

#[tokio::test]
async fn multi_frame_profile_on_local_connection() {
    let listener = TcpListener::bind(("127.0.0.1", 0)).await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let secret = secret_key().unwrap();
    let content = "x".repeat(204_800);
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut channel = wire::Channel::connect(socket, &secret, false)
            .await
            .unwrap();
        let text: String = channel.read().await.unwrap();
        channel.write(&text).await.unwrap();
    });
    let socket = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
    let mut channel = wire::Channel::connect(socket, &secret, true).await.unwrap();
    channel.write(&content).await.unwrap();
    let response: String = channel.read().await.unwrap();
    assert!(response == content);
    server.await.unwrap();
}

#[tokio::test]
async fn backups_and_status_exclude_private_pairing_data_and_leave_keeps_records() {
    let (_scratch, app) = empty();
    book(&app, "before");
    let link = Link {
        ip: "192.168.0.32".into(),
        client: Some(Peer {
            id: "0000000000000123".into(),
            key: secret_key().unwrap(),
            os: "macos".into(),
            at: 1,
            shared_conflicts: 0,
        }),
        ..Default::default()
    };
    set_config(&app.db().unwrap(), LINK, &link).unwrap();
    let prefs = json!({"holo-theme":"dark"});
    prepare(&app, &prefs).unwrap();
    let view = control(app.clone(), "status", "", prefs.clone(), false)
        .await
        .unwrap();
    assert_eq!(view["role"], "client");
    assert!(view.get("key").is_none() && view.get("client").is_none());
    let archive = std::fs::read_dir(app.data_dir.join("资料备份"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let snapshot =
        rusqlite::Connection::open_with_flags(archive, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let n = |sql| snapshot.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    assert_eq!(
        n("SELECT count(*) FROM preferences WHERE key LIKE 'lan_%'"),
        0
    );
    assert_eq!(n("SELECT count(*) FROM bookmarks"), 1);
    let view = control(app.clone(), "leave", "", prefs, false)
        .await
        .unwrap();
    assert_eq!(view["role"], "off");
    assert_eq!(ids(&app), vec!["before"]);
    assert!(check(&app).unwrap().client.is_none());
}

#[test]
fn independent_saved_fan_work_and_nonportable_history() {
    let (_first, a) = empty();
    let (_second, b) = empty();
    book(&a, "work");
    let item = store::bookmarks(&a.db().unwrap()).unwrap().remove(0);
    let row = json!({"saved":{"work":{"item":item,"author":"test","legacy":false,"links":[]}},"read":["private"]});
    set_config(&a.db().unwrap(), "fan_personal_v1", &row).unwrap();
    cycle(&a, &b, Personal, false);
    let from_b = || config::<Value>(&b.db().unwrap(), "fan_personal_v1").unwrap();
    assert_eq!(from_b()["saved"]["work"]["item"]["id"], "work");
    assert!(from_b().get("read").is_none());
    set_config(&b.db().unwrap(), "fan_personal_v1", &json!({"saved":{}})).unwrap();
    cycle(&a, &b, Personal, false);
    let after = config::<Value>(&a.db().unwrap(), "fan_personal_v1").unwrap();
    assert_eq!(after["read"], row["read"]);
    assert_eq!(after["saved"], json!({}));
}
