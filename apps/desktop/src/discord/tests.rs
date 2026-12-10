use super::*;

const TMDB: &str = "https://image.tmdb.org/t/p/w500/poster.jpg";

fn prefs() -> Prefs {
    Prefs {
        enabled: true,
        hide_details: false,
        button: true,
    }
}

fn live() -> Watching {
    Watching {
        kind: Kind::Live,
        title: Some("Example One".into()),
        subtitle: Some("Evening News".into()),
        art: Some(TMDB.into()),
        adult: false,
        paused: false,
        start_ms: Some(1_000_000),
        end_ms: Some(2_800_000),
    }
}

#[test]
fn activity_type_is_watching_not_playing() {
    for status in [Status::Browsing, Status::Watching(live())] {
        let p = build(&status, &prefs());
        let v = serde_json::to_value(p.activity()).unwrap();
        assert_eq!(v["type"], 3, "{v}");
    }
}

#[test]
fn live_shows_channel_programme_art_and_bar() {
    let p = build(&Status::Watching(live()), &prefs());
    assert_eq!(p.details.as_deref(), Some("Example One"));
    assert_eq!(p.state.as_deref(), Some("Evening News"));
    assert_eq!(p.large_image, TMDB);
    assert_eq!(p.small_image, Some("live"));
    assert_eq!((p.start_ms, p.end_ms), (Some(1_000_000), Some(2_800_000)));
    let v = serde_json::to_value(p.activity()).unwrap();
    assert_eq!(v["timestamps"]["start"], 1_000_000);
    assert_eq!(v["buttons"][0]["url"], REPO_URL);
}

#[test]
fn only_tmdb_art_is_sent() {
    let mut w = live();
    w.art = Some("http://192.168.1.10:9191/api/channels/logos/1/cache/".into());
    assert_eq!(
        build(&Status::Watching(w), &prefs()).large_image,
        "downlink"
    );
    let mut w = live();
    w.art = None;
    assert_eq!(
        build(&Status::Watching(w), &prefs()).large_image,
        "downlink"
    );
}

#[test]
fn paused_keeps_title_drops_timer() {
    let mut w = live();
    w.paused = true;
    let p = build(&Status::Watching(w), &prefs());
    assert_eq!(p.details.as_deref(), Some("Example One"));
    assert_eq!(p.state.as_deref(), Some("Paused · Evening News"));
    assert_eq!(p.small_image, Some("paused"));
    assert_eq!((p.start_ms, p.end_ms), (None, None));
    let v = serde_json::to_value(p.activity()).unwrap();
    assert!(v.get("timestamps").is_none());
}

#[test]
fn browsing_is_logo_only() {
    let p = build(&Status::Browsing, &prefs());
    assert_eq!(p.details.as_deref(), Some("Browsing"));
    assert_eq!(p.state, None);
    assert_eq!(p.large_image, "downlink");
    assert_eq!(p.small_image, None);
    assert_eq!(p.start_ms, None);
}

#[test]
fn adult_and_hide_details_are_generic() {
    let mut adult = live();
    adult.adult = true;
    let hidden = Prefs {
        hide_details: true,
        ..prefs()
    };
    for (w, pr) in [(adult, prefs()), (live(), hidden)] {
        let p = build(&Status::Watching(w), &pr);
        assert_eq!(p.details.as_deref(), Some("Watching live TV"));
        assert_eq!(p.state, None);
        assert_eq!(p.large_image, "downlink");
        assert_eq!(p.large_text.as_deref(), Some("Downlink"));
        assert_eq!(p.start_ms, Some(1_000_000), "timer kept");
        let json = serde_json::to_string(&p.activity()).unwrap();
        assert!(!json.contains("Example One") && !json.contains("Evening News"));
    }
    let movie = Watching {
        kind: Kind::Movie,
        title: Some("The Paper Orchard".into()),
        subtitle: None,
        adult: true,
        ..live()
    };
    let p = build(&Status::Watching(movie), &prefs());
    assert_eq!(p.details.as_deref(), Some("Watching a movie"));
    let ep = Watching {
        kind: Kind::Episode,
        paused: true,
        ..live()
    };
    let p = build(&Status::Watching(ep), &hidden);
    assert_eq!(p.details.as_deref(), Some("Watching a show"));
    assert_eq!(p.state.as_deref(), Some("Paused"));
}

#[test]
fn episode_and_recording_lines() {
    let ep = Watching {
        kind: Kind::Episode,
        title: Some("Harbor Lights".into()),
        subtitle: Some("S2E5 · The Tide".into()),
        ..live()
    };
    let p = build(&Status::Watching(ep), &prefs());
    assert_eq!(p.details.as_deref(), Some("Harbor Lights"));
    assert_eq!(p.state.as_deref(), Some("S2E5 · The Tide"));
    assert_eq!(p.small_image, Some("vod"));
    let rec = Watching {
        kind: Kind::Recording,
        title: Some("Evening News".into()),
        subtitle: None,
        art: None,
        ..live()
    };
    let p = build(&Status::Watching(rec), &prefs());
    assert_eq!(p.state.as_deref(), Some("Recording"));
}

#[test]
fn button_follows_setting() {
    let off = Prefs {
        button: false,
        ..prefs()
    };
    let v = serde_json::to_value(build(&Status::Browsing, &off).activity()).unwrap();
    assert!(v.get("buttons").is_none());
    let v = serde_json::to_value(build(&Status::Browsing, &prefs()).activity()).unwrap();
    assert_eq!(v["buttons"][0]["label"], "Get Downlink");
}

#[test]
fn text_is_clamped_to_discord_limits() {
    let long = "x".repeat(300);
    let t = text(Some(&long)).unwrap();
    assert_eq!(t.chars().count(), MAX_TEXT);
    assert!(t.ends_with('…'));
    assert_eq!(text(Some("a")), None);
    assert_eq!(text(Some("  ")), None);
    assert_eq!(text(Some("ok")).as_deref(), Some("ok"));
    let mut w = live();
    w.title = Some("A".into());
    let p = build(&Status::Watching(w), &prefs());
    assert_eq!(
        p.details.as_deref(),
        Some("Watching live TV"),
        "short title falls back"
    );
}

#[test]
fn end_before_start_is_dropped() {
    let mut w = live();
    w.end_ms = Some(500);
    let p = build(&Status::Watching(w), &prefs());
    assert_eq!(p.end_ms, None);
}

#[test]
fn small_timestamp_drift_is_not_an_update() {
    let a = build(&Status::Watching(live()), &prefs());
    let mut w = live();
    w.start_ms = Some(1_000_800);
    w.end_ms = Some(2_800_800);
    assert!(a.same(&build(&Status::Watching(w), &prefs())));
    let mut w = live();
    w.start_ms = Some(1_060_000);
    assert!(!a.same(&build(&Status::Watching(w), &prefs())));
}

#[test]
fn prefs_default_from_settings() {
    let p = Prefs::from_settings(&serde_json::json!({}));
    assert_eq!(
        p,
        Prefs {
            enabled: true,
            hide_details: false,
            button: true
        }
    );
    let p = Prefs::from_settings(&serde_json::json!({
        "discordPresence": false,
        "discordPresenceHideDetails": true,
        "discordPresenceButton": false,
    }));
    assert!(!p.enabled && p.hide_details && !p.button);
}
