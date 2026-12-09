#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Guide metadata (categories, rating, repeat) for a windowed Dispatcharr guide: read from the
//! server's XMLTV output, joined by channel number, kept across grid refreshes, classified into
//! genre buckets by the user's settings. Synthetic fixtures only.

use std::sync::Arc;

use downlink_core::auth::MemorySecretStore;
use downlink_core::service::{AddSourceInput, GuideArgs, Service};
use downlink_core::store::Store;
use serde_json::{Value, json};
use wiremock::matchers::{header, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const KEY: &str = "sk_test_service_key_abcdef123";
const START: i64 = 1_735_725_600; // 2025-01-01T10:00:00Z
const OUTPUT_EPG: &str = include_str!("fixtures/dispatcharr/output_epg.xml");

macro_rules! fixture {
    ($name:literal) => {
        serde_json::from_str::<Value>(include_str!(concat!("fixtures/dispatcharr/", $name)))
            .unwrap()
    };
}

async fn get(server: &MockServer, p: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(p))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

async fn mount_server(server: &MockServer, output_epg: ResponseTemplate) {
    get(server, "/api/core/version/", fixture!("version.json")).await;
    get(server, "/api/accounts/users/me/", fixture!("me.json")).await;
    get(server, "/api/core/settings/", fixture!("settings.json")).await;
    get(
        server,
        "/api/core/streamprofiles/",
        fixture!("stream_profiles.json"),
    )
    .await;
    get(server, "/api/channels/groups/", fixture!("groups.json")).await;
    get(server, "/api/epg/grid/", fixture!("grid.json")).await;
    for (n, f) in [
        ("1", fixture!("channels_page1.json")),
        ("2", fixture!("channels_page2.json")),
        ("3", fixture!("channels_page3.json")),
    ] {
        Mock::given(method("GET"))
            .and(path("/api/channels/channels/"))
            .and(query_param("page", n))
            .respond_with(ResponseTemplate::new(200).set_body_json(f))
            .mount(server)
            .await;
    }
    for m in ["GET", "PUT"] {
        Mock::given(method(m))
            .and(path(
                "/api/accounts/users/me/app-data/com.downlink.state.v1/",
            ))
            .respond_with(ResponseTemplate::new(if m == "GET" { 404 } else { 200 }))
            .mount(server)
            .await;
    }
    Mock::given(method("GET"))
        .and(path("/output/epg"))
        .and(header("X-API-Key", KEY))
        .respond_with(output_epg)
        .mount(server)
        .await;
}

async fn added(output_epg: ResponseTemplate) -> (MockServer, Arc<Service>, i64, tempfile::TempDir) {
    let server = MockServer::start().await;
    mount_server(&server, output_epg).await;
    let dir = tempfile::tempdir().unwrap();
    let svc = Service::with_store(
        Store::open_memory().await.unwrap(),
        Arc::new(MemorySecretStore::new()),
        dir.path().join("img"),
        "0.0.0-test".into(),
    );
    let input: AddSourceInput = serde_json::from_value(json!({
        "kind": "dispatcharr", "name": "Test", "url": server.uri(), "apiKey": KEY, "allowSelfSigned": false
    }))
    .unwrap();
    let s = svc.add_source(input).await.unwrap();
    (server, svc, s.id, dir)
}

async fn guide(svc: &Service) -> Vec<Value> {
    let g = svc
        .get_guide(GuideArgs {
            start: START,
            end: START + 4 * 3600,
            channel_offset: 0,
            channel_limit: Some(10),
            group_id: None,
        })
        .await
        .unwrap();
    g.programmes
        .iter()
        .map(|p| serde_json::to_value(p).unwrap())
        .collect()
}

fn by_title<'a>(progs: &'a [Value], t: &str) -> &'a Value {
    progs.iter().find(|p| p["title"] == t).unwrap()
}

async fn ingest_fixture(svc: &Service, sid: i64) -> downlink_core::xmltv::ingest::MetaReport {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("epg.xml");
    std::fs::write(&file, OUTPUT_EPG).unwrap();
    downlink_core::xmltv::ingest::ingest_meta_by_number(
        svc.store(),
        sid,
        file,
        chrono_tz::Tz::UTC,
        0,
    )
    .await
    .unwrap()
}

/// A server that refuses `/output/epg` (LAN-only policy) still syncs; the guide just has no
/// categories.
#[tokio::test]
async fn forbidden_output_epg_leaves_the_sync_and_guide_intact() {
    let (server, svc, _sid, _d) = added(ResponseTemplate::new(403)).await;
    let asked = server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path() == "/output/epg")
        .count();
    assert_eq!(asked, 1, "asked once, with the source's key");
    let progs = guide(&svc).await;
    assert!(!progs.is_empty());
    let morning = by_title(&progs, "Morning Show");
    assert!(
        morning.get("categories").is_none(),
        "empty categories are omitted"
    );
    assert_eq!(morning["genre"], Value::Null);
    assert!(!svc.guide_has_categories().await.unwrap());
}

/// Channel ids in `/output/epg` are channel numbers, and the grid's tvg ids differ from them:
/// the join goes by number. Metadata survives a grid refresh and follows the genre settings.
#[tokio::test]
async fn output_epg_metadata_joins_by_channel_number_and_survives_grid_refresh() {
    let (_server, svc, sid, _d) = added(ResponseTemplate::new(403)).await;
    let r = ingest_fixture(&svc, sid).await;
    assert_eq!(r.parsed, 5);
    assert_eq!(
        r.unmatched, 2,
        "channel 99 and a tvg-id-keyed row match no number"
    );
    assert_eq!(r.rows, 2, "rows without metadata are not stored");

    let progs = guide(&svc).await;
    let morning = by_title(&progs, "Morning Show");
    assert_eq!(morning["categories"], json!(["Series", "News"]));
    assert_eq!(morning["genre"], "news");
    assert_eq!(morning["isRepeat"], false);
    let film = by_title(&progs, "Channel Two Film");
    assert_eq!(film["genre"], "movie", "comedy is off by default");
    assert_eq!(film["isRepeat"], true);
    assert_eq!(film["rating"], "TV-PG");
    assert_eq!(by_title(&progs, "Midday News")["genre"], Value::Null);
    assert!(svc.guide_has_categories().await.unwrap());

    // A grid refresh rewrites the programme rows; the metadata stays.
    svc.sync_source(sid).await.unwrap();
    let progs = guide(&svc).await;
    assert_eq!(by_title(&progs, "Morning Show")["genre"], "news");
    assert_eq!(by_title(&progs, "Channel Two Film")["isRepeat"], true);

    // Settings decide the buckets: news off, comedy on (a film stays a film), a custom rule.
    svc.set_settings(json!({ "guide": {
        "genres": { "news": { "enabled": false }, "comedy": { "enabled": true } },
        "genreRules": [ { "match": "series", "genre": "kids" } ]
    }}))
    .await
    .unwrap();
    let progs = guide(&svc).await;
    assert_eq!(
        by_title(&progs, "Morning Show")["genre"],
        "kids",
        "custom rule first"
    );
    assert_eq!(by_title(&progs, "Channel Two Film")["genre"], "movie");
}

/// A 200 is downloaded and its validators kept, so the next sync asks "changed?" first.
#[tokio::test]
async fn output_epg_validators_are_kept() {
    let (_server, svc, sid, _d) = added(
        ResponseTemplate::new(200)
            .insert_header("ETag", "\"v1\"")
            .set_body_string(OUTPUT_EPG),
    )
    .await;
    let (v, _) = svc
        .store()
        .kv_get(&format!("guide_meta.{sid}"))
        .await
        .unwrap()
        .expect("state saved");
    let v: Value = serde_json::from_str(&v).unwrap();
    assert_eq!(v["validators"]["etag"], "\"v1\"");
    assert!(
        !v.to_string().contains("/output/epg"),
        "validators are keyed by a URL hash, never the URL"
    );
}
