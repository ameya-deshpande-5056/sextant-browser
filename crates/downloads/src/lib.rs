//! M7 built-in download manager core, modelled on qtIDM (MIT License).
//!
//! Runs in the Browser Main process sharing `sextant-net` / `sextant-net-policy`.
//! Pure safe Rust — zero `unsafe` blocks.

pub mod part_file;
pub mod sniff;

use sextant_net_policy::{PolicyError, check_replay_safe};

/// Minimum remaining bytes required before dynamically splitting an active segment (4 KiB aligned).
const MIN_SPLIT_BYTES: u64 = 64 * 1024;

/// Maximum exponential backoff delay in milliseconds (60 seconds).
const MAX_BACKOFF_MS: u64 = 60_000;

/// Maximum segments permitted per download (matches qtIDM's 32-connection cap).
pub const MAX_SEGMENTS: usize = 32;

/// A single contiguous byte range `[start, end]` (inclusive) managed by [`SegmentPlanner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    /// Stable segment identifier.
    pub id: u32,
    /// First byte index (inclusive).
    pub start: u64,
    /// Last byte index (inclusive).
    pub end: u64,
    /// Bytes durably committed to the `.part` file.
    pub committed: u64,
    /// Whether a worker currently holds a claim on this segment.
    pub active: bool,
}

impl Segment {
    /// Returns the number of bytes remaining to download in this segment.
    #[must_use]
    pub const fn remaining(&self) -> u64 {
        let total = self.end.saturating_sub(self.start).saturating_add(1);
        total.saturating_sub(self.committed)
    }
}

/// 4 KiB page-aligned dynamic segment planner with two-phase claim/commit tracking.
#[derive(Debug, Clone)]
pub struct SegmentPlanner {
    total_len: Option<u64>,
    segments: Vec<Segment>,
    next_id: u32,
}

impl SegmentPlanner {
    /// Creates an initial segmented plan dividing `total_len` across up to `requested_segments`
    /// (clamped to `1..=MAX_SEGMENTS`).
    #[must_use]
    pub fn new(total_len: u64, requested_segments: usize) -> Self {
        if total_len == 0 {
            return Self::single_stream();
        }
        let count = requested_segments.clamp(1, MAX_SEGMENTS);
        let chunk = total_len.div_ceil(count as u64);
        let mut segments = Vec::with_capacity(count);
        let mut start = 0u64;
        let mut next_id = 0u32;
        while start < total_len {
            let end = start.saturating_add(chunk).min(total_len) - 1;
            segments.push(Segment {
                id: next_id,
                start,
                end,
                committed: 0,
                active: false,
            });
            next_id += 1;
            start = end + 1;
        }
        Self {
            total_len: Some(total_len),
            segments,
            next_id,
        }
    }

    /// Creates a non-splittable single-connection fallback plan (for unknown size or `POST`).
    #[must_use]
    pub fn single_stream() -> Self {
        Self {
            total_len: None,
            segments: vec![Segment {
                id: 0,
                start: 0,
                end: 0,
                committed: 0,
                active: false,
            }],
            next_id: 1,
        }
    }

    /// Returns all segments in the plan.
    #[must_use]
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Claims the next idle incomplete segment for a worker connection.
    pub fn claim_next(&mut self) -> Option<u32> {
        let seg = self
            .segments
            .iter_mut()
            .find(|s| !s.active && (self.total_len.is_none() || s.remaining() > 0))?;
        seg.active = true;
        Some(seg.id)
    }

    /// Commits `bytes` of progress to segment `id` and clears its active flag if complete.
    pub fn commit_progress(&mut self, id: u32, bytes: u64) {
        if let Some(seg) = self.segments.iter_mut().find(|s| s.id == id) {
            let max_total = seg.end.saturating_sub(seg.start).saturating_add(1);
            if self.total_len.is_some() {
                seg.committed = seg.committed.saturating_add(bytes).min(max_total);
                if seg.remaining() == 0 {
                    seg.active = false;
                }
            } else {
                seg.committed = seg.committed.saturating_add(bytes);
            }
        }
    }

    /// Returns the remaining bytes for segment `id`.
    #[must_use]
    pub fn remaining_for(&self, id: u32) -> Option<u64> {
        self.segments
            .iter()
            .find(|s| s.id == id)
            .map(Segment::remaining)
    }

    /// Dynamically splits the largest remaining segment in half (4 KiB page-aligned).
    ///
    /// Returns the new segment's ID if a split occurred, or `None` for single-stream mode or
    /// when no segment has at least [`MIN_SPLIT_BYTES`] remaining.
    pub fn split_largest(&mut self) -> Option<u32> {
        self.total_len?;
        if self.segments.len() >= MAX_SEGMENTS {
            return None;
        }
        let (idx, _) = self
            .segments
            .iter()
            .enumerate()
            .max_by_key(|(_, s)| s.remaining())?;
        let seg = &self.segments[idx];
        let rem = seg.remaining();
        if rem < MIN_SPLIT_BYTES {
            return None;
        }
        let uncomm_start = seg.start + seg.committed;
        let half = (rem / 2) & !0xFFF; // 4 KiB page alignment
        if half == 0 {
            return None;
        }
        let split_point = uncomm_start + half;
        let new_end = seg.end;
        let new_id = self.next_id;
        self.next_id += 1;

        self.segments[idx].end = split_point - 1;
        self.segments.push(Segment {
            id: new_id,
            start: split_point,
            end: new_end,
            committed: 0,
            active: false,
        });
        Some(new_id)
    }

    /// Returns the total committed byte count across all segments.
    #[must_use]
    pub fn downloaded_bytes(&self) -> u64 {
        self.segments.iter().map(|s| s.committed).sum()
    }

    /// Returns `true` when every byte of a known-length download has been committed.
    #[must_use]
    pub fn is_complete(&self) -> bool {
        self.total_len.is_some() && self.segments.iter().all(|s| s.remaining() == 0)
    }
}

/// Validates that an HTTP method may be segmented or replayed (never `POST`).
pub fn validate_segmented_method(method: &str) -> Result<(), PolicyError> {
    check_replay_safe(method)
}

/// Remote validator metadata used to confirm a partial `.part` file may safely resume.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResumeValidator {
    /// Server `ETag` header value.
    pub etag: Option<String>,
    /// Server `Last-Modified` header value.
    pub last_modified: Option<String>,
    /// Remote content length in bytes.
    pub total_len: Option<u64>,
}

/// Returns `true` only if `previous` and `current` validators match strongly enough to resume.
#[must_use]
pub fn can_resume(previous: &ResumeValidator, current: &ResumeValidator) -> bool {
    if previous.total_len != current.total_len {
        return false;
    }
    if let (Some(a), Some(b)) = (&previous.etag, &current.etag) {
        return a == b;
    }
    if let (Some(a), Some(b)) = (&previous.last_modified, &current.last_modified) {
        return a == b;
    }
    false
}

/// Computes capped exponential retry backoff delay in milliseconds (`500ms * 2^attempt`).
#[must_use]
pub fn backoff_delay_ms(attempt: u32) -> u64 {
    let shift = attempt.min(16);
    500u64.saturating_mul(1u64 << shift).min(MAX_BACKOFF_MS)
}

/// Pending entry in a [`DownloadQueue`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueueItem {
    /// Stable download entry ID.
    pub id: u64,
    /// Scheduling priority (`-100..=100`, higher dispatches first).
    pub priority: i8,
}

/// Named download queue with independent concurrency limit, pause/resume, and priority dispatch.
#[derive(Debug, Clone)]
pub struct DownloadQueue {
    name: String,
    max_concurrent: usize,
    paused: bool,
    pending: Vec<QueueItem>,
    active: Vec<u64>,
}

impl DownloadQueue {
    /// Creates a new queue with `max_concurrent` clamped to `1..=64`.
    #[must_use]
    pub fn new(name: impl Into<String>, max_concurrent: usize) -> Self {
        Self {
            name: name.into(),
            max_concurrent: max_concurrent.clamp(1, 64),
            paused: false,
            pending: Vec::new(),
            active: Vec::new(),
        }
    }

    /// Returns the queue's display name.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Enqueues an item (sorted on dispatch by highest priority first).
    pub fn enqueue(&mut self, item: QueueItem) {
        self.pending.push(item);
    }

    /// Pauses dispatching new items without stopping active transfers.
    pub fn pause(&mut self) {
        self.paused = true;
    }

    /// Resumes dispatching queued items.
    pub fn resume(&mut self) {
        self.paused = false;
    }

    /// Pops and marks active the highest-priority pending item, if allowed by pause/concurrency.
    pub fn dispatch_next(&mut self) -> Option<u64> {
        if self.paused || self.active.len() >= self.max_concurrent || self.pending.is_empty() {
            return None;
        }
        let (best_idx, _) = self
            .pending
            .iter()
            .enumerate()
            .max_by_key(|(_, item)| item.priority)?;
        let item = self.pending.remove(best_idx);
        self.active.push(item.id);
        Some(item.id)
    }

    /// Removes `id` from the active transfer list when finished or paused.
    pub fn mark_finished(&mut self, id: u64) {
        self.active.retain(|&active_id| active_id != id);
    }
}

/// Errors returned by [`parse_hls_playlist`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HlsError {
    /// Missing `#EXTM3U` header.
    InvalidHeader,
    /// Playlist uses DRM encryption (refused rather than circumvented).
    DrmUnsupported,
}

/// Parsed HLS media playlist metadata for parallel segment fetching.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlsPlaylist {
    /// Maximum segment duration in seconds (`#EXT-X-TARGETDURATION`).
    pub target_duration_secs: u64,
    /// Optional fMP4 initialization segment URI (`#EXT-X-MAP`).
    pub init_segment: Option<String>,
    /// Ordered media segment URIs.
    pub segments: Vec<String>,
    /// Whether `#EXT-X-ENDLIST` is present (VOD vs live).
    pub is_endlist: bool,
}

/// Parses an M3U8 HLS media playlist, explicitly refusing DRM streams.
pub fn parse_hls_playlist(text: &str) -> Result<HlsPlaylist, HlsError> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("#EXTM3U") {
        return Err(HlsError::InvalidHeader);
    }
    let mut target_duration_secs = 0u64;
    let mut init_segment = None;
    let mut segments = Vec::new();
    let mut is_endlist = false;

    for line in lines {
        if line.starts_with("#EXT-X-KEY:") {
            let upper = line.to_ascii_uppercase();
            if upper.contains("SAMPLE-AES")
                || upper.contains("WIDEVINE")
                || upper.contains("PLAYREADY")
                || upper.contains("FAIRPLAY")
                || upper.contains("COM.APPLE.STREAMINGKEYDELIVERY")
            {
                return Err(HlsError::DrmUnsupported);
            }
        } else if let Some(val) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            target_duration_secs = val.trim().parse().unwrap_or(0);
        } else if let Some(val) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(uri_part) = val.split(',').find_map(|kv| kv.trim().strip_prefix("URI=")) {
                init_segment = Some(uri_part.trim_matches('"').to_owned());
            }
        } else if line == "#EXT-X-ENDLIST" {
            is_endlist = true;
        } else if !line.starts_with('#') {
            segments.push(line.to_owned());
        }
    }

    Ok(HlsPlaylist {
        target_duration_secs,
        init_segment,
        segments,
        is_endlist,
    })
}
