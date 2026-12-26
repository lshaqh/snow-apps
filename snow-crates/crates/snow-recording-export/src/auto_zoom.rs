//! Camera-style auto zoom ("运镜"): after a recording finishes, plan a handful of
//! zoom shots around clicks, drags, typing and scrolling, then sample a smooth
//! camera track per exported frame.
//!
//! This is an independent Rust port of the `RecordingAutoZoom` planner used by
//! PastePlus (GPL-3.0); only the behavioural model (shot clustering, easing and
//! spring-following parameters) is mirrored so the two tools feel alike.

use std::cmp::Ordering;

/// How strongly the camera may push in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomIntensity {
    Light,
    Standard,
    Strong,
}

impl ZoomIntensity {
    pub const fn max_scale(self) -> f64 {
        match self {
            Self::Light => 1.5,
            Self::Strong => 2.2,
            Self::Standard => 1.8,
        }
    }
}

/// How quickly the camera pulls back after activity stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomSensitivity {
    Low,
    Standard,
    High,
}

/// Normalised pointer observation (0..1 relative to the recording canvas).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomCursorSample {
    pub time: f64,
    pub x: f64,
    pub y: f64,
}

impl ZoomCursorSample {
    pub fn is_inside(&self) -> bool {
        self.x >= 0.0 && self.x <= 1.0 && self.y >= 0.0 && self.y <= 1.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomInputKind {
    MouseDown,
    MouseUp,
    Scroll,
    KeyDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomMouseButton {
    Left,
    Right,
    Other,
}

/// One input observation. Only timing is kept for scroll and keyboard events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomInputEvent {
    pub time: f64,
    pub kind: ZoomInputKind,
    pub x: f64,
    pub y: f64,
    pub button: Option<ZoomMouseButton>,
}

impl ZoomInputEvent {
    pub fn is_inside(&self) -> bool {
        self.x >= 0.0 && self.x <= 1.0 && self.y >= 0.0 && self.y <= 1.0
    }
}

/// Pointer and input history of one recording. Times are seconds from the
/// first frame and coordinates are normalised to the recorded canvas.
#[derive(Clone, Debug, Default)]
pub struct ZoomTelemetry {
    pub cursor: Vec<ZoomCursorSample>,
    pub events: Vec<ZoomInputEvent>,
    pub duration: f64,
    pub selection_width: f64,
    pub selection_height: f64,
}

/// One planned zoom shot. Adjacent shots whose end touches the next start are
/// joined into one pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZoomShot {
    pub start: f64,
    pub end: f64,
    pub anchor_time: f64,
    pub center_x: f64,
    pub center_y: f64,
    pub scale: f64,
}

/// Camera state for one sample time. `scale == 1` shows the whole canvas.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraKeyframe {
    pub time: f64,
    pub scale: f64,
    pub center_x: f64,
    pub center_y: f64,
}

impl CameraKeyframe {
    pub fn identity(time: f64) -> Self {
        Self {
            time,
            scale: 1.0,
            center_x: 0.5,
            center_y: 0.5,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CameraTrack {
    pub fps: u32,
    pub keyframes: Vec<CameraKeyframe>,
}

impl CameraTrack {
    /// Camera at `time` (seconds), linearly interpolated between fixed-rate
    /// keyframes. An empty track means the whole canvas.
    pub fn sample(&self, time: f64) -> CameraKeyframe {
        if time.is_nan() {
            return CameraKeyframe::identity(0.0);
        }
        if !time.is_finite() {
            return match (self.keyframes.first(), self.keyframes.last()) {
                (Some(first), Some(_)) if time == f64::NEG_INFINITY => *first,
                (Some(_), Some(last)) if time == f64::INFINITY => *last,
                _ => CameraKeyframe::identity(0.0),
            };
        }
        if self.keyframes.is_empty() {
            return CameraKeyframe::identity(time);
        }
        let first = self.keyframes[0];
        let last = *self.keyframes.last().expect("non-empty keyframes");
        if time <= first.time {
            return first;
        }
        if time >= last.time {
            return last;
        }
        let position = time * f64::from(self.fps.max(1));
        let lower = (position.floor() as isize).clamp(0, self.keyframes.len() as isize - 1) as usize;
        let upper = (lower + 1).min(self.keyframes.len() - 1);
        let a = self.keyframes[lower];
        let b = self.keyframes[upper];
        let span = b.time - a.time;
        let t = if span > 0.0 {
            ((time - a.time) / span).clamp(0.0, 1.0)
        } else {
            0.0
        };
        CameraKeyframe {
            time,
            scale: a.scale + (b.scale - a.scale) * t,
            center_x: a.center_x + (b.center_x - a.center_x) * t,
            center_y: a.center_y + (b.center_y - a.center_y) * t,
        }
    }
}

#[derive(Clone, Debug)]
pub struct ZoomPlan {
    pub shots: Vec<ZoomShot>,
    pub track: CameraTrack,
}

impl ZoomPlan {
    /// No shots: export the recording unchanged (no extra resampling work).
    pub fn is_identity(&self) -> bool {
        self.shots.is_empty()
    }

    pub fn sample(&self, time: f64) -> CameraKeyframe {
        self.track.sample(time)
    }
}

/// Planner parameters. Values mirror the "standard" look of the reference
/// implementation; sensitivity presets scale the hold/cluster timings.
#[derive(Clone, Copy, Debug)]
pub struct AutoZoomTuning {
    pub min_selection_edge: f64,
    pub min_visible_points: f64,
    pub min_scale: f64,
    pub cluster_gap: f64,
    pub focus_margin: f64,
    pub lead_in: f64,
    pub hold: f64,
    pub min_shot_duration: f64,
    pub connect_gap: f64,
    pub drag_distance: f64,
    pub scroll_burst_duration: f64,
    pub scroll_burst_gap: f64,
    pub safe_zone_inset: f64,
    pub zoom_in_duration: f64,
    pub zoom_out_duration: f64,
    pub pan_base_duration: f64,
    pub pan_duration_per_view: f64,
    pub max_pan_duration: f64,
    pub min_move_duration: f64,
    pub pan_hop_threshold: f64,
    pub follow_stiffness: f64,
}

impl Default for AutoZoomTuning {
    fn default() -> Self {
        Self {
            min_selection_edge: 360.0,
            min_visible_points: 240.0,
            min_scale: 1.4,
            cluster_gap: 2.0,
            focus_margin: 0.08,
            lead_in: 0.7,
            hold: 1.2,
            min_shot_duration: 1.5,
            connect_gap: 1.2,
            drag_distance: 0.03,
            scroll_burst_duration: 1.0,
            scroll_burst_gap: 0.3,
            safe_zone_inset: 0.25,
            zoom_in_duration: 0.7,
            zoom_out_duration: 0.8,
            pan_base_duration: 0.45,
            pan_duration_per_view: 0.25,
            max_pan_duration: 1.0,
            min_move_duration: 0.35,
            pan_hop_threshold: 1.0,
            follow_stiffness: 4.0,
        }
    }
}

impl AutoZoomTuning {
    pub fn for_sensitivity(sensitivity: ZoomSensitivity) -> Self {
        match sensitivity {
            ZoomSensitivity::Low => Self {
                hold: 2.0,
                cluster_gap: 3.0,
                connect_gap: 1.8,
                min_shot_duration: 2.0,
                ..Self::default()
            },
            ZoomSensitivity::High => Self {
                hold: 0.6,
                cluster_gap: 1.2,
                connect_gap: 0.8,
                min_shot_duration: 1.2,
                ..Self::default()
            },
            ZoomSensitivity::Standard => Self::default(),
        }
    }
}

/// Largest scale allowed for this selection and intensity, or `None` when the
/// selection is too small for zooming to help.
pub fn effective_max_scale(
    selection_width: f64,
    selection_height: f64,
    intensity: ZoomIntensity,
    tuning: &AutoZoomTuning,
) -> Option<f64> {
    let short_edge = selection_width.min(selection_height);
    if !short_edge.is_finite() || short_edge < tuning.min_selection_edge {
        return None;
    }
    let limit = intensity.max_scale().min(short_edge / tuning.min_visible_points);
    (limit >= tuning.min_scale).then_some(limit)
}

/// Build the full camera plan for a finished recording.
pub fn plan_auto_zoom(
    telemetry: &ZoomTelemetry,
    intensity: ZoomIntensity,
    sensitivity: ZoomSensitivity,
    fps: u32,
) -> ZoomPlan {
    let tuning = AutoZoomTuning::for_sensitivity(sensitivity);
    let shots = plan_shots(telemetry, intensity, &tuning);
    let track = plan_camera_track(telemetry, &shots, fps, &tuning);
    ZoomPlan { shots, track }
}

/// Combine automatic camera zoom with manually directed keyframes recorded
/// while the user drove the camera (configurable toggle shortcut, mouse focus,
/// wheel zoom). Manual
/// segments override the automatic plan; outside them the automatic track is
/// kept unchanged.
pub fn plan_camera_zoom_with_manual(
    telemetry: &ZoomTelemetry,
    manual_events: &[snow_recording_model::RecordedInputEvent],
    auto_enabled: bool,
    intensity: ZoomIntensity,
    sensitivity: ZoomSensitivity,
    duration: f64,
    fps: u32,
) -> Option<ZoomPlan> {
    use snow_recording_model::RecordedInput;

    let mut frames = Vec::new();
    for event in manual_events {
        if let RecordedInput::CameraKeyframe(frame) = &event.event {
            frames.push((event.timestamp_ms as f64 / 1000.0, *frame));
        }
    }
    let auto = if auto_enabled {
        plan_auto_zoom(telemetry, intensity, sensitivity, fps)
    } else {
        ZoomPlan {
            shots: Vec::new(),
            track: CameraTrack {
                fps: fps.max(1),
                keyframes: Vec::new(),
            },
        }
    };
    if frames.is_empty() {
        return (!auto.is_identity()).then_some(auto);
    }

    // Group keyframes into (start, end, samples) segments.
    let mut segments: Vec<(f64, f64, Vec<(f64, CameraKeyframe)>)> = Vec::new();
    let mut current: Option<(f64, Vec<(f64, CameraKeyframe)>)> = None;
    for (time, frame) in frames {
        if frame.active {
            let keyframe = CameraKeyframe {
                time,
                scale: f64::from(frame.scale),
                center_x: f64::from(frame.center_x),
                center_y: f64::from(frame.center_y),
            };
            let entry = current.get_or_insert_with(|| (time, Vec::new()));
            entry.1.push((time, keyframe));
        } else if let Some((start, points)) = current.take()
            && !points.is_empty()
        {
            segments.push((start, time, points));
        }
    }
    if let Some((start, points)) = current.take()
        && !points.is_empty()
    {
        segments.push((start, duration, points));
    }
    if segments.is_empty() {
        return (!auto.is_identity()).then_some(auto);
    }

    let shots: Vec<ZoomShot> = segments
        .iter()
        .map(|(start, end, points)| ZoomShot {
            start: *start,
            end: *end,
            anchor_time: points[0].0,
            center_x: points[0].1.center_x,
            center_y: points[0].1.center_y,
            scale: points
                .iter()
                .map(|point| point.1.scale)
                .fold(0.0_f64, f64::max),
        })
        .collect();

    let fps = fps.max(1);
    let step = 1.0 / f64::from(fps);
    let total = ((duration / step).ceil() as usize).max(1);
    let auto_frames = auto.track.keyframes.len();
    let mut keyframes = if auto_frames == total {
        auto.track.keyframes
    } else {
        (0..total)
            .map(|i| CameraKeyframe::identity(i as f64 * step))
            .collect()
    };
    for i in 0..total {
        keyframes[i].time = i as f64 * step;
    }
    let fade = 0.25_f64;
    for (start, end, points) in &segments {
        let first = points[0].1;
        let last = points.last().expect("non-empty manual segment").1;
        for (i, keyframe) in keyframes.iter_mut().enumerate() {
            let t = i as f64 * step;
            if t < *start || t > *end {
                continue;
            }
            let mut camera = last;
            for pair in points.windows(2) {
                if t >= pair[0].0 && t <= pair[1].0 {
                    let span = pair[1].0 - pair[0].0;
                    let alpha = if span > 0.0 {
                        ((t - pair[0].0) / span).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    camera = CameraKeyframe {
                        time: t,
                        scale: pair[0].1.scale + (pair[1].1.scale - pair[0].1.scale) * alpha,
                        center_x: pair[0].1.center_x
                            + (pair[1].1.center_x - pair[0].1.center_x) * alpha,
                        center_y: pair[0].1.center_y
                            + (pair[1].1.center_y - pair[0].1.center_y) * alpha,
                    };
                    break;
                }
            }
            if t < first.time {
                camera = first;
            }
            let mix = (((t - *start) / fade).clamp(0.0, 1.0))
                .min(((*end - t) / fade).clamp(0.0, 1.0));
            *keyframe = CameraKeyframe {
                time: t,
                scale: 1.0 + (camera.scale - 1.0) * mix,
                center_x: 0.5 + (camera.center_x - 0.5) * mix,
                center_y: 0.5 + (camera.center_y - 0.5) * mix,
            };
        }
    }
    Some(ZoomPlan {
        shots,
        track: CameraTrack { fps, keyframes },
    })
}

#[derive(Clone, Copy, Debug)]
struct Attention {
    start: f64,
    end: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

#[derive(Clone, Copy, Debug)]
struct Cluster {
    first: f64,
    last: f64,
    min_x: f64,
    min_y: f64,
    max_x: f64,
    max_y: f64,
}

fn sorted_events(telemetry: &ZoomTelemetry) -> Vec<ZoomInputEvent> {
    let mut events: Vec<ZoomInputEvent> = telemetry
        .events
        .iter()
        .copied()
        .filter(|item| {
            item.time.is_finite() && item.x.is_finite() && item.y.is_finite()
        })
        .collect();
    events.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(Ordering::Equal));
    events
}

fn attention_points(events: &[ZoomInputEvent], duration: f64, tuning: &AutoZoomTuning) -> Vec<Attention> {
    let mut result = Vec::new();
    for (index, item) in events.iter().enumerate() {
        if item.kind != ZoomInputKind::MouseDown
            || !item.is_inside()
            || item.time < 0.0
            || item.time > duration
        {
            continue;
        }
        let mut release: Option<ZoomInputEvent> = None;
        for candidate in events.iter().skip(index + 1) {
            if candidate.time - item.time > 3.0 {
                break;
            }
            if candidate.kind == ZoomInputKind::MouseUp && candidate.button == item.button {
                release = Some(*candidate);
                break;
            }
        }
        match release {
            Some(up)
                if (up.x - item.x).hypot(up.y - item.y) >= tuning.drag_distance =>
            {
                let end_x = up.x.clamp(0.0, 1.0);
                let end_y = up.y.clamp(0.0, 1.0);
                result.push(Attention {
                    start: item.time,
                    end: up.time.min(duration),
                    min_x: item.x.min(end_x),
                    min_y: item.y.min(end_y),
                    max_x: item.x.max(end_x),
                    max_y: item.y.max(end_y),
                });
            }
            _ => result.push(Attention {
                start: item.time,
                end: item.time,
                min_x: item.x,
                min_y: item.y,
                max_x: item.x,
                max_y: item.y,
            }),
        }
    }
    result
}

fn scroll_burst_starts(events: &[ZoomInputEvent], tuning: &AutoZoomTuning) -> Vec<f64> {
    let mut starts = Vec::new();
    let mut burst_start: Option<f64> = None;
    let mut last_scroll = f64::NEG_INFINITY;
    let flush = |burst_start: &mut Option<f64>, last_scroll: f64, starts: &mut Vec<f64>| {
        if let Some(start) = *burst_start
            && last_scroll - start >= tuning.scroll_burst_duration
        {
            starts.push(start);
        }
        *burst_start = None;
    };
    for item in events {
        if item.kind != ZoomInputKind::Scroll {
            continue;
        }
        if burst_start.is_none() || item.time - last_scroll > tuning.scroll_burst_gap {
            flush(&mut burst_start, last_scroll, &mut starts);
            burst_start = Some(item.time);
        }
        last_scroll = item.time;
    }
    flush(&mut burst_start, last_scroll, &mut starts);
    starts
}

fn extend_with_typing(
    cluster: &mut Cluster,
    key_index: &mut usize,
    key_times: &[f64],
    scroll_bursts: &[f64],
    tuning: &AutoZoomTuning,
    limit: f64,
) {
    while *key_index < key_times.len() && key_times[*key_index] < limit {
        let time = key_times[*key_index];
        let last = cluster.last;
        if time >= last
            && time - last <= tuning.cluster_gap
            && !scroll_bursts
                .iter()
                .any(|&start| start > last && start <= time)
        {
            cluster.last = time;
        }
        *key_index += 1;
    }
}

fn plan_shots(
    telemetry: &ZoomTelemetry,
    intensity: ZoomIntensity,
    tuning: &AutoZoomTuning,
) -> Vec<ZoomShot> {
    let duration = telemetry.duration;
    if !duration.is_finite() || duration <= 0.0 {
        return Vec::new();
    }
    let Some(max_scale) = effective_max_scale(
        telemetry.selection_width,
        telemetry.selection_height,
        intensity,
        tuning,
    ) else {
        return Vec::new();
    };
    let events = sorted_events(telemetry);
    let attentions = attention_points(&events, duration, tuning);
    if attentions.is_empty() {
        return Vec::new();
    }
    let scroll_bursts = scroll_burst_starts(&events, tuning);
    let key_times: Vec<f64> = events
        .iter()
        .filter(|item| item.kind == ZoomInputKind::KeyDown)
        .map(|item| item.time)
        .collect();

    let max_span = 1.0 / tuning.min_scale - tuning.focus_margin * 2.0;
    let mut clusters: Vec<Cluster> = Vec::new();
    let mut current: Option<Cluster> = None;
    let mut key_index = 0usize;

    for attention in &attentions {
        if let Some(mut open) = current.take() {
            extend_with_typing(
                &mut open,
                &mut key_index,
                &key_times,
                &scroll_bursts,
                tuning,
                attention.start,
            );
            let min_x = open.min_x.min(attention.min_x);
            let min_y = open.min_y.min(attention.min_y);
            let max_x = open.max_x.max(attention.max_x);
            let max_y = open.max_y.max(attention.max_y);
            let close_in_time = attention.start - open.last <= tuning.cluster_gap;
            let fits_in_view = max_x - min_x <= max_span && max_y - min_y <= max_span;
            let open_last = open.last;
            let interrupted_by_scroll = scroll_bursts
                .iter()
                .any(|&start| start > open_last && start <= attention.start);
            if close_in_time && fits_in_view && !interrupted_by_scroll {
                open.last = open.last.max(attention.end);
                open.min_x = min_x;
                open.min_y = min_y;
                open.max_x = max_x;
                open.max_y = max_y;
                current = Some(open);
                continue;
            }
            clusters.push(open);
        }
        current = Some(Cluster {
            first: attention.start,
            last: attention.end,
            min_x: attention.min_x,
            min_y: attention.min_y,
            max_x: attention.max_x,
            max_y: attention.max_y,
        });
    }
    if let Some(mut remaining) = current.take() {
        extend_with_typing(
            &mut remaining,
            &mut key_index,
            &key_times,
            &scroll_bursts,
            tuning,
            f64::INFINITY,
        );
        clusters.push(remaining);
    }

    let mut shots: Vec<ZoomShot> = clusters
        .iter()
        .map(|cluster| {
            let width = cluster.max_x - cluster.min_x + tuning.focus_margin * 2.0;
            let height = cluster.max_y - cluster.min_y + tuning.focus_margin * 2.0;
            let fit_scale = 1.0 / width.max(height);
            let scale = fit_scale.clamp(tuning.min_scale, max_scale);
            let (center_x, center_y) = clamp_center(
                (cluster.min_x + cluster.max_x) / 2.0,
                (cluster.min_y + cluster.max_y) / 2.0,
                scale,
            );
            let start = (cluster.first - tuning.lead_in).max(0.0);
            let mut end = duration.min((cluster.last + tuning.hold).max(start + tuning.min_shot_duration));
            for &scroll in &scroll_bursts {
                if scroll > cluster.last && scroll < end {
                    end = scroll;
                    break;
                }
            }
            ZoomShot {
                start,
                end,
                anchor_time: cluster.first,
                center_x,
                center_y,
                scale,
            }
        })
        .collect();

    // Resolve overlaps and join near shots into pans so the camera never
    // zooms out and back in between two close subjects.
    for index in 1..shots.len() {
        let previous = shots[index - 1];
        let mut next = shots[index];
        if next.start < previous.end {
            let boundary = next
                .start
                .max(clusters[index - 1].last)
                .min(next.anchor_time);
            shots[index - 1].end = boundary;
            next.start = boundary;
        } else if next.start - previous.end < tuning.connect_gap {
            shots[index - 1].end = next.start;
        }
        shots[index] = next;
    }
    shots.retain(|shot| shot.end > shot.start);
    shots
}

/// Clamp a camera centre so the visible rectangle never leaves the canvas.
pub fn clamp_center(x: f64, y: f64, scale: f64) -> (f64, f64) {
    let half = 1.0 / (2.0 * scale.max(1.0));
    ((x.clamp(half, 1.0 - half)), (y.clamp(half, 1.0 - half)))
}

#[derive(Clone, Copy, Debug)]
struct CameraState {
    scale: f64,
    x: f64,
    y: f64,
}

#[derive(Clone, Copy, Debug)]
struct CameraMove {
    from: CameraState,
    to: CameraState,
    start: f64,
    duration: f64,
    hop: f64,
}

impl CameraMove {
    fn state(&self, time: f64) -> Option<CameraState> {
        let raw = (time - self.start) / self.duration.max(0.001);
        if raw >= 1.0 {
            return None;
        }
        let e = camera_ease(raw.max(0.0));
        let log_scale = self.from.scale.ln()
            + (self.to.scale.ln() - self.from.scale.ln()) * e
            - self.hop * (std::f64::consts::PI * e).sin();
        Some(CameraState {
            scale: log_scale.exp(),
            x: self.from.x + (self.to.x - self.from.x) * e,
            y: self.from.y + (self.to.y - self.from.y) * e,
        })
    }
}

/// Critically damped spring with an analytical step (stable at any frame rate).
#[derive(Clone, Copy, Debug)]
struct Spring {
    value: f64,
    velocity: f64,
}

impl Spring {
    fn new(value: f64) -> Self {
        Self {
            value,
            velocity: 0.0,
        }
    }

    fn step(&mut self, target: f64, omega: f64, dt: f64) {
        let delta = self.value - target;
        let decay = (-omega * dt).exp();
        let temp = (self.velocity + omega * delta) * dt;
        self.value = target + (delta + temp) * decay;
        self.velocity = (self.velocity - omega * temp) * decay;
    }

    fn pin(&mut self, value: f64) {
        self.value = value;
        self.velocity = 0.0;
    }
}

fn plan_camera_track(
    telemetry: &ZoomTelemetry,
    shots: &[ZoomShot],
    frames_per_second: u32,
    tuning: &AutoZoomTuning,
) -> CameraTrack {
    let fps = frames_per_second.max(1);
    if shots.is_empty() || !telemetry.duration.is_finite() || telemetry.duration <= 0.0 {
        return CameraTrack {
            fps,
            keyframes: Vec::new(),
        };
    }
    let dt = 1.0 / f64::from(fps);
    let frame_count = (telemetry.duration * f64::from(fps)).ceil() as usize + 1;
    let mut cursor: Vec<ZoomCursorSample> = telemetry
        .cursor
        .iter()
        .copied()
        .filter(|sample| {
            sample.time.is_finite() && sample.x.is_finite() && sample.y.is_finite()
        })
        .collect();
    cursor.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(Ordering::Equal));

    let mut camera = CameraState {
        scale: 1.0,
        x: 0.5,
        y: 0.5,
    };
    let mut move_state: Option<CameraMove> = None;
    let mut follow_target = (0.5, 0.5);
    let mut follow_x = Spring::new(0.5);
    let mut follow_y = Spring::new(0.5);
    let mut active_shot: Option<usize> = None;
    let mut shot_index = 0usize;
    let mut cursor_index = 0usize;
    let mut keyframes = Vec::with_capacity(frame_count);

    for frame in 0..frame_count {
        let time = (frame as f64 * dt).min(telemetry.duration);
        while shot_index < shots.len() && shots[shot_index].end <= time {
            shot_index += 1;
        }
        let shot = if shot_index < shots.len() && shots[shot_index].start <= time {
            Some(shot_index)
        } else {
            None
        };
        if shot != active_shot {
            let target = match shot {
                Some(index) => CameraState {
                    scale: shots[index].scale,
                    x: shots[index].center_x,
                    y: shots[index].center_y,
                },
                None => CameraState {
                    scale: 1.0,
                    x: camera.x,
                    y: camera.y,
                },
            };
            let deadline = shot.map(|index| shots[index].anchor_time);
            move_state = Some(make_move(
                camera,
                target,
                time,
                deadline,
                active_shot.is_none(),
                tuning,
            ));
            follow_target = (target.x, target.y);
            active_shot = shot;
        }
        if let Some(state) = move_state.as_ref().and_then(|mv| mv.state(time)) {
            camera = state;
        } else {
            if let Some(finished) = move_state.take() {
                camera = finished.to;
                follow_x.pin(camera.x);
                follow_y.pin(camera.y);
            }
            if let Some(index) = shot
                && time >= shots[index].anchor_time
                && let Some(position) = monotonic_cursor_position(&cursor, &mut cursor_index, time)
            {
                follow_target = follow_target_vector(follow_target, position, camera.scale, tuning);
                follow_x.step(follow_target.0, tuning.follow_stiffness, dt);
                follow_y.step(follow_target.1, tuning.follow_stiffness, dt);
                camera.x = follow_x.value;
                camera.y = follow_y.value;
            }
        }
        camera.scale = camera.scale.max(1.0);
        let (clamped_x, clamped_y) = clamp_center(camera.x, camera.y, camera.scale);
        if clamped_x != camera.x {
            follow_x.pin(clamped_x);
        }
        if clamped_y != camera.y {
            follow_y.pin(clamped_y);
        }
        camera.x = clamped_x;
        camera.y = clamped_y;
        keyframes.push(CameraKeyframe {
            time,
            scale: camera.scale,
            center_x: camera.x,
            center_y: camera.y,
        });
    }
    CameraTrack { fps, keyframes }
}

fn make_move(
    from: CameraState,
    to: CameraState,
    time: f64,
    deadline: Option<f64>,
    zooming_in: bool,
    tuning: &AutoZoomTuning,
) -> CameraMove {
    let mut duration;
    let mut hop = 0.0;
    if to.scale <= 1.0001 {
        duration = tuning.zoom_out_duration;
    } else if zooming_in || from.scale <= 1.0001 {
        duration = tuning.zoom_in_duration;
    } else {
        let distance = (to.x - from.x).hypot(to.y - from.y);
        let tighter = from.scale.min(to.scale);
        let views = distance * tighter;
        duration = (tuning.pan_base_duration + tuning.pan_duration_per_view * views)
            .min(tuning.max_pan_duration);
        if views > tuning.pan_hop_threshold {
            // Pull back mid-pan enough to see both ends, but never more than
            // half the current zoom in log space.
            let mid_scale = (1.0 / (distance + 1.0 / from.scale.max(to.scale)))
                .clamp(1.0, tighter);
            hop = (tighter.ln() - mid_scale.ln()).clamp(0.0, tighter.ln() / 2.0);
        }
    }
    if let Some(land_by) = deadline {
        duration = duration.min((land_by - time).max(tuning.min_move_duration));
    }
    CameraMove {
        from,
        to,
        start: time,
        duration,
        hop,
    }
}

/// Camera easing `cubic-bezier(0.35, 0, 0.15, 1)`: gentle start, quick middle,
/// soft landing.
pub fn camera_ease(t: f64) -> f64 {
    cubic_bezier(0.35, 0.0, 0.15, 1.0, t)
}

pub fn cubic_bezier(x1: f64, y1: f64, x2: f64, y2: f64, t: f64) -> f64 {
    let x = t.clamp(0.0, 1.0);
    let sample = |a: f64, b: f64, u: f64| {
        let v = 1.0 - u;
        3.0 * a * v * v * u + 3.0 * b * v * u * u + u * u * u
    };
    let mut low = 0.0;
    let mut high = 1.0;
    let mut u = x;
    for _ in 0..40 {
        let current = sample(x1, x2, u);
        if (current - x).abs() < 1e-7 {
            break;
        }
        if current < x {
            low = u;
        } else {
            high = u;
        }
        u = (low + high) / 2.0;
    }
    sample(y1, y2, u)
}

/// Move the camera only as far as needed to keep the pointer inside the safe
/// zone.
fn follow_target_vector(
    center: (f64, f64),
    cursor: (f64, f64),
    scale: f64,
    tuning: &AutoZoomTuning,
) -> (f64, f64) {
    let span = 1.0 / scale.max(1.0);
    let reach = span / 2.0 - span * tuning.safe_zone_inset.clamp(0.0, 0.49);
    let mut x = center.0;
    let mut y = center.1;
    if cursor.0 < x - reach {
        x = cursor.0 + reach;
    }
    if cursor.0 > x + reach {
        x = cursor.0 - reach;
    }
    if cursor.1 < y - reach {
        y = cursor.1 + reach;
    }
    if cursor.1 > y + reach {
        y = cursor.1 - reach;
    }
    clamp_center(x, y, scale)
}

fn monotonic_cursor_position(
    samples: &[ZoomCursorSample],
    index: &mut usize,
    time: f64,
) -> Option<(f64, f64)> {
    if samples.is_empty() {
        return None;
    }
    if *index > samples.len()
        || (*index > 0 && samples[*index - 1].time >= time)
    {
        *index = 0;
    }
    while *index < samples.len() && samples[*index].time < time {
        *index += 1;
    }
    let after = samples.get(*index).copied();
    let before = (*index)
        .checked_sub(1)
        .and_then(|i| samples.get(i).copied());
    match (before, after) {
        (Some(b), Some(a)) if a.time > b.time => {
            if !b.is_inside() || !a.is_inside() {
                return None;
            }
            let t = (time - b.time) / (a.time - b.time);
            Some((b.x + (a.x - b.x) * t, b.y + (a.y - b.y) * t))
        }
        (Some(only_before), _) => only_before
            .is_inside()
            .then_some((only_before.x, only_before.y)),
        (None, Some(only_after)) => only_after
            .is_inside()
            .then_some((only_after.x, only_after.y)),
        _ => None,
    }
}

/// Resample the composed RGBA frame with the camera viewport. `scale == 1`
/// is a no-op. Output keeps `width × height`; pixels outside the visible
/// window are never sampled and the window is clamped to the canvas.
pub fn apply_camera_zoom(
    pixels: &mut [u8],
    width: u32,
    height: u32,
    scale: f64,
    center_x: f64,
    center_y: f64,
    scratch: &mut Vec<u8>,
) {
    let w = width as usize;
    let h = height as usize;
    let expected = w.saturating_mul(h).saturating_mul(4);
    if w == 0 || h == 0 || expected == 0 || pixels.len() < expected || !scale.is_finite() {
        return;
    }
    let scale = scale.max(1.0);
    if scale <= 1.0001 {
        return;
    }
    let wf = w as f64;
    let hf = h as f64;
    let view_w = wf / scale;
    let view_h = hf / scale;
    let left = (center_x * wf - view_w / 2.0).clamp(0.0, (wf - view_w).max(0.0));
    let top = (center_y * hf - view_h / 2.0).clamp(0.0, (hf - view_h).max(0.0));

    let axis = |out_len: usize, window_start: f64, window_len: f64, full: f64| {
        let step = window_len / out_len as f64;
        let mut table = Vec::with_capacity(out_len);
        for out_index in 0..out_len {
            let source = (window_start + (out_index as f64 + 0.5) * step - 0.5)
                .clamp(0.0, (full - 1.0).max(0.0));
            let max_index = if full >= 1.0 { full as usize - 1 } else { 0 };
            let low = (source.floor() as usize).min(max_index);
            let frac = (source - low as f64).clamp(0.0, 1.0);
            let high = (low + 1).min(max_index);
            table.push((low, high, frac));
        }
        table
    };
    let x_table = axis(w, left, view_w, wf);
    let y_table = axis(h, top, view_h, hf);

    scratch.resize(expected, 0);
    for (oy, &(y0, y1, ty)) in y_table.iter().enumerate() {
        let row0 = y0 * w * 4;
        let row1 = y1 * w * 4;
        let out_row = oy * w * 4;
        let inv_ty = 1.0 - ty;
        for (ox, &(x0, x1, tx)) in x_table.iter().enumerate() {
            let inv_tx = 1.0 - tx;
            let i00 = row0 + x0 * 4;
            let i01 = row0 + x1 * 4;
            let i10 = row1 + x0 * 4;
            let i11 = row1 + x1 * 4;
            let w00 = inv_tx * inv_ty;
            let w01 = tx * inv_ty;
            let w10 = inv_tx * ty;
            let w11 = tx * ty;
            let o = out_row + ox * 4;
            for channel in 0..4 {
                let value = f64::from(pixels[i00 + channel]) * w00
                    + f64::from(pixels[i01 + channel]) * w01
                    + f64::from(pixels[i10 + channel]) * w10
                    + f64::from(pixels[i11 + channel]) * w11;
                scratch[o + channel] = value.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    pixels[..expected].copy_from_slice(&scratch[..expected]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_events_produces_identity_plan() {
        let telemetry = ZoomTelemetry {
            duration: 5.0,
            selection_width: 1920.0,
            selection_height: 1080.0,
            ..Default::default()
        };
        let plan = plan_auto_zoom(&telemetry, ZoomIntensity::Standard, ZoomSensitivity::Standard, 60);
        assert!(plan.is_identity());
    }

    #[test]
    fn a_click_produces_a_zoom_shot_and_identity_outside() {
        let mut telemetry = ZoomTelemetry {
            duration: 6.0,
            selection_width: 1920.0,
            selection_height: 1080.0,
            ..Default::default()
        };
        telemetry.events.push(ZoomInputEvent {
            time: 2.0,
            kind: ZoomInputKind::MouseDown,
            x: 0.25,
            y: 0.5,
            button: Some(ZoomMouseButton::Left),
        });
        telemetry.events.push(ZoomInputEvent {
            time: 2.1,
            kind: ZoomInputKind::MouseUp,
            x: 0.25,
            y: 0.5,
            button: Some(ZoomMouseButton::Left),
        });
        let plan = plan_auto_zoom(&telemetry, ZoomIntensity::Standard, ZoomSensitivity::Standard, 60);
        assert_eq!(plan.shots.len(), 1);
        let shot = plan.shots[0];
        assert!(shot.scale > 1.4);
        let early = plan.sample(0.0);
        assert_eq!(early.scale, 1.0);
        let inside = plan.sample(2.0);
        assert!((inside.scale - shot.scale).abs() < 0.5);
    }

    #[test]
    fn tiny_selections_are_not_zoomed() {
        let mut telemetry = ZoomTelemetry {
            duration: 6.0,
            selection_width: 320.0,
            selection_height: 240.0,
            ..Default::default()
        };
        telemetry.events.push(ZoomInputEvent {
            time: 2.0,
            kind: ZoomInputKind::MouseDown,
            x: 0.5,
            y: 0.5,
            button: Some(ZoomMouseButton::Left),
        });
        let plan = plan_auto_zoom(&telemetry, ZoomIntensity::Standard, ZoomSensitivity::Standard, 60);
        assert!(plan.is_identity());
    }
}
