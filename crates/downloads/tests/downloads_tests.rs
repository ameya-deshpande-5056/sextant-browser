//! M7-01 acceptance tests for `sextant-downloads` (modelled on qtIDM, MIT License).

use sextant_downloads::{
    DownloadQueue, HlsError, QueueItem, ResumeValidator, SegmentPlanner, backoff_delay_ms,
    can_resume, parse_hls_playlist, validate_segmented_method,
};

#[test]
fn segment_planner_partitions_splits_and_completes_cleanly() {
    let total = 1024 * 1024; // 1 MiB
    let mut planner = SegmentPlanner::new(total, 4);
    assert_eq!(planner.segments().len(), 4);

    // Every byte covered with no gaps or overlaps.
    let mut cursor = 0;
    for seg in planner.segments() {
        assert_eq!(seg.start, cursor);
        assert!(seg.end >= seg.start);
        cursor = seg.end + 1;
    }
    assert_eq!(cursor, total);

    // Commit half of segment 0 and split the largest remaining segment.
    let seg0 = planner.claim_next().expect("claim seg0");
    planner.commit_progress(seg0, 64 * 1024);
    let split_id = planner.split_largest().expect("split largest");
    assert_eq!(planner.segments().len(), 5);
    assert!(planner.segments().iter().any(|s| s.id == split_id));

    // Complete all segments.
    for id in planner.segments().iter().map(|s| s.id).collect::<Vec<_>>() {
        let remaining = planner.remaining_for(id).expect("remaining");
        planner.commit_progress(id, remaining);
    }
    assert!(planner.is_complete());
    assert_eq!(planner.downloaded_bytes(), total);
}

#[test]
fn single_connection_fallback_for_post_and_unknown_size() {
    assert!(validate_segmented_method("GET").is_ok());
    assert!(validate_segmented_method("HEAD").is_ok());
    assert!(validate_segmented_method("POST").is_err());

    let mut single = SegmentPlanner::single_stream();
    assert_eq!(single.segments().len(), 1);
    assert!(single.split_largest().is_none());
}

#[test]
fn resume_validator_checks_etag_and_last_modified() {
    let v = ResumeValidator {
        etag: Some("\"abc123\"".to_owned()),
        last_modified: Some("Wed, 01 Jan 2026 00:00:00 GMT".to_owned()),
        total_len: Some(4096),
    };
    assert!(can_resume(&v, &v));

    let changed_etag = ResumeValidator {
        etag: Some("\"xyz999\"".to_owned()),
        ..v.clone()
    };
    assert!(!can_resume(&v, &changed_etag));

    let changed_len = ResumeValidator {
        total_len: Some(8192),
        ..v.clone()
    };
    assert!(!can_resume(&v, &changed_len));
}

#[test]
fn backoff_is_monotonic_and_capped() {
    let d0 = backoff_delay_ms(0);
    let d1 = backoff_delay_ms(1);
    let d2 = backoff_delay_ms(2);
    let d_big = backoff_delay_ms(30);
    assert!(d0 < d1 && d1 < d2);
    assert!(d_big <= 60_000);
}

#[test]
fn queue_scheduler_respects_concurrency_pause_and_priority() {
    let mut q = DownloadQueue::new("Main", 2);
    q.enqueue(QueueItem { id: 1, priority: 0 });
    q.enqueue(QueueItem {
        id: 2,
        priority: 10,
    });
    q.enqueue(QueueItem { id: 3, priority: 5 });

    assert_eq!(q.dispatch_next(), Some(2));
    assert_eq!(q.dispatch_next(), Some(3));
    assert_eq!(q.dispatch_next(), None, "concurrency limit 2 enforced");

    q.pause();
    q.mark_finished(2);
    assert_eq!(q.dispatch_next(), None, "paused queue must not dispatch");

    q.resume();
    assert_eq!(q.dispatch_next(), Some(1));
}

#[test]
fn hls_parser_extracts_segments_and_refuses_drm() {
    let playlist = "\
#EXTM3U
#EXT-X-VERSION:7
#EXT-X-TARGETDURATION:6
#EXT-X-MAP:URI=\"init.mp4\"
#EXTINF:6.0,
seg0.m4s
#EXTINF:6.0,
seg1.m4s
#EXT-X-ENDLIST
";
    let parsed = parse_hls_playlist(playlist).expect("valid HLS playlist");
    assert_eq!(parsed.target_duration_secs, 6);
    assert_eq!(parsed.init_segment.as_deref(), Some("init.mp4"));
    assert_eq!(parsed.segments, vec!["seg0.m4s", "seg1.m4s"]);
    assert!(parsed.is_endlist);

    let drm_playlist = "\
#EXTM3U
#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://widevine\"
#EXTINF:4.0,
enc0.ts
";
    let err = parse_hls_playlist(drm_playlist).expect_err("DRM must be refused");
    assert!(matches!(err, HlsError::DrmUnsupported));
}
