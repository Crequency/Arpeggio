//! Pure geometry + time math for the FilterTab pointer-trail echo.
//!
//! It deliberately knows nothing about Slint hover state. Input is the raw
//! pointer sample stream captured by platform.rs before winit buffers moves.

pub const TAB_COUNT: usize = 7;
/// Do not invent a path across a long sample gap (pointer was stationary or
/// no messages arrived). A fresh sample only lights the tab it lands on.
pub const MAX_INTERP_GAP_MS: u32 = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub t_ms: u32,
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    pub idx: usize,
    pub enter_ms: u32,
    pub exit_ms: u32,
}

pub struct Trail {
    fade_ms: u32,
    /// Last time the pointer was known to be inside / exiting each tab.
    last_seen: [Option<u32>; TAB_COUNT],
    /// Latest pointer position while it is inside the window. None after
    /// winit CursorLeft / reset.
    cursor: Option<(f32, f32)>,
    last_sample: Option<Sample>,
}

impl Trail {
    pub fn new(fade_ms: u32) -> Self {
        Self {
            fade_ms,
            last_seen: [None; TAB_COUNT],
            cursor: None,
            last_sample: None,
        }
    }

    pub fn reset(&mut self) {
        self.last_seen = [None; TAB_COUNT];
        self.cursor = None;
        self.last_sample = None;
    }

    #[cfg(test)]
    pub fn last_seen(&self, idx: usize) -> Option<u32> {
        self.last_seen.get(idx).copied().flatten()
    }

    pub fn cursor(&self) -> Option<(f32, f32)> {
        self.cursor
    }

    /// Pointer left the window: stop holding the tab it was in and let that
    /// tab's trail fade from this moment. No path is bridged across the leave.
    pub fn leave_window(&mut self, now_ms: u32, rects: &[Rect; TAB_COUNT]) {
        if let Some((x, y)) = self.cursor {
            if let Some(idx) = rects.iter().position(|r| r.contains(x, y)) {
                self.last_seen[idx] = Some(now_ms);
            }
        }
        self.cursor = None;
        self.last_sample = None;
    }

    /// Feed one raw sample (logical window coordinates, GetMessageTime ms).
    /// Returns the tabs crossed by the previous -> current segment in travel
    /// order, with linearly interpolated enter/exit times.
    pub fn ingest(&mut self, s: Sample, rects: &[Rect; TAB_COUNT]) -> Vec<Hit> {
        let mut hits = Vec::new();
        let prev_cursor = self.cursor;
        let prev = self.last_sample;
        let mut interpolated = false;

        if let Some(p) = prev {
            let dt = s.t_ms.wrapping_sub(p.t_ms);
            if dt <= MAX_INTERP_GAP_MS {
                // A straight segment is the only path information we actually
                // observed between two samples. Use real message time deltas.
                let ax = p.x as f64;
                let ay = p.y as f64;
                let bx = s.x as f64;
                let by = s.y as f64;
                let mut hs = Vec::new();
                for (idx, r) in rects.iter().enumerate() {
                    if let Some((t0, t1)) = clip_to_rect(ax, ay, bx, by, r) {
                        let enter = p.t_ms.wrapping_add((dt as f64 * t0).round() as u32);
                        let exit = p.t_ms.wrapping_add((dt as f64 * t1).round() as u32);
                        hs.push(Hit {
                            idx,
                            enter_ms: enter,
                            exit_ms: exit,
                        });
                    }
                }
                hs.sort_by_key(|h| (h.exit_ms, h.enter_ms, h.idx));
                for h in &hs {
                    self.last_seen[h.idx] = Some(h.exit_ms);
                }
                hits = hs;
                interpolated = true;
            }
        }

        if !interpolated {
            // No previous point (or long gap): only the landing point counts.
            // If we were holding a tab, leaving it starts its fade now.
            if let Some((px, py)) = prev_cursor {
                if let Some(old) = rects.iter().position(|r| r.contains(px, py)) {
                    if !rects[old].contains(s.x, s.y) {
                        self.last_seen[old] = Some(s.t_ms);
                    }
                }
            }
            if let Some(idx) = rects.iter().position(|r| r.contains(s.x, s.y)) {
                self.last_seen[idx] = Some(s.t_ms);
                hits.push(Hit {
                    idx,
                    enter_ms: s.t_ms,
                    exit_ms: s.t_ms,
                });
            }
        }

        self.cursor = Some((s.x, s.y));
        self.last_sample = Some(s);
        hits
    }

    fn current_tab(&self, rects: &[Rect; TAB_COUNT]) -> Option<usize> {
        let (x, y) = self.cursor?;
        rects.iter().position(|r| r.contains(x, y))
    }

    /// level_i(now) = 1 while the pointer is inside tab i, else linear falloff
    /// from last_seen with a tail of fade_ms.
    pub fn levels(&self, now_ms: u32, rects: &[Rect; TAB_COUNT]) -> [f32; TAB_COUNT] {
        let cur = self.current_tab(rects);
        let mut out = [0.0f32; TAB_COUNT];
        for i in 0..TAB_COUNT {
            if cur == Some(i) {
                out[i] = 1.0;
            } else if let Some(ls) = self.last_seen[i] {
                let elapsed = now_ms.wrapping_sub(ls);
                if elapsed < self.fade_ms {
                    out[i] = 1.0 - elapsed as f32 / self.fade_ms as f32;
                }
            }
        }
        out
    }

    /// True only while some non-held tab still has a visible fading trail.
    /// A tab held under a stationary pointer (or the all-zero state) needs no
    /// further timer tick; the next winit CursorMoved wake restarts work.
    pub fn needs_animation(&self, now_ms: u32, rects: &[Rect; TAB_COUNT]) -> bool {
        let cur = self.current_tab(rects);
        let lv = self.levels(now_ms, rects);
        lv.iter()
            .enumerate()
            .any(|(i, &v)| v > 0.0 && cur != Some(i))
    }
}

fn clip_to_rect(ax: f64, ay: f64, bx: f64, by: f64, r: &Rect) -> Option<(f64, f64)> {
    let dx = bx - ax;
    let dy = by - ay;
    let mut t0 = 0.0f64;
    let mut t1 = 1.0f64;
    for (p, d, lo, hi) in [
        (ax, dx, r.x as f64, (r.x + r.w) as f64),
        (ay, dy, r.y as f64, (r.y + r.h) as f64),
    ] {
        if d.abs() < 1e-9 {
            if p < lo || p > hi {
                return None;
            }
        } else {
            let mut a = (lo - p) / d;
            let mut b = (hi - p) / d;
            if a > b {
                std::mem::swap(&mut a, &mut b);
            }
            t0 = t0.max(a);
            t1 = t1.min(b);
            if t0 > t1 {
                return None;
            }
        }
    }
    Some((t0.clamp(0.0, 1.0), t1.clamp(0.0, 1.0)))
}

/// Generic dynamic target registry for the app-wide hover trail.
/// Slots are stable integers allocated by the UI layout itself (static controls
/// use fixed slots, list/toolbar targets derive their slot from the visible
/// window + item position, emoji cells from row/column). A slot may be replaced
/// or removed as layout changes; removing clears its last_seen so a reused slot
/// can never resurrect an old trail.
pub struct Board {
    fade_ms: u32,
    rects: Vec<Option<Rect>>,
    last_seen: Vec<Option<u32>>,
    cursor: Option<(f32, f32)>,
    last_sample: Option<Sample>,
}

impl Board {
    pub fn new(fade_ms: u32) -> Self {
        Self {
            fade_ms,
            rects: Vec::new(),
            last_seen: Vec::new(),
            cursor: None,
            last_sample: None,
        }
    }

    pub fn set_rect(&mut self, slot: usize, rect: Option<Rect>) {
        let Some(slot_len) = slot.checked_add(1) else {
            return;
        };
        if slot >= self.rects.len() {
            self.rects.resize(slot_len, None);
            self.last_seen.resize(slot_len, None);
        }
        match rect {
            Some(r)
                if r.x.is_finite()
                    && r.y.is_finite()
                    && r.w.is_finite()
                    && r.h.is_finite()
                    && r.w > 0.0
                    && r.h > 0.0 =>
            {
                self.rects[slot] = Some(r);
            }
            _ => {
                self.rects[slot] = None;
                self.last_seen[slot] = None;
            }
        }
    }

    #[allow(dead_code)]
    pub fn rect(&self, slot: usize) -> Option<Rect> {
        self.rects.get(slot).copied().flatten()
    }

    /// Clear geometry AND trail state. Called before an epoch re-report, on
    /// scroll/layout changes and when the target tree may have been replaced.
    pub fn clear_rects(&mut self) {
        self.rects.clear();
        self.last_seen.clear();
        self.cursor = None;
        self.last_sample = None;
    }

    /// Drop only trail state; valid geometry may stay registered (used by the
    /// generic cancel path where layout has not changed).
    pub fn reset_trail(&mut self) {
        self.last_seen.fill(None);
        self.cursor = None;
        self.last_sample = None;
    }

    pub fn cursor(&self) -> Option<(f32, f32)> {
        self.cursor
    }

    #[allow(dead_code)]
    pub fn has_rects(&self) -> bool {
        self.rects.iter().any(|r| r.is_some())
    }

    pub fn ingest(&mut self, s: Sample) -> Vec<Hit> {
        let mut hits = Vec::new();
        let prev_cursor = self.cursor;
        let prev = self.last_sample;
        let mut interpolated = false;

        if let Some(p) = prev {
            let dt = s.t_ms.wrapping_sub(p.t_ms);
            if dt <= MAX_INTERP_GAP_MS {
                let ax = p.x as f64;
                let ay = p.y as f64;
                let bx = s.x as f64;
                let by = s.y as f64;
                let mut hs = Vec::new();
                for (slot, rob) in self.rects.iter().enumerate() {
                    let Some(r) = rob else { continue };
                    if let Some((t0, t1)) = clip_to_rect(ax, ay, bx, by, r) {
                        let enter = p.t_ms.wrapping_add((dt as f64 * t0).round() as u32);
                        let exit = p.t_ms.wrapping_add((dt as f64 * t1).round() as u32);
                        hs.push(Hit {
                            idx: slot,
                            enter_ms: enter,
                            exit_ms: exit,
                        });
                    }
                }
                hs.sort_by_key(|h| (h.exit_ms, h.enter_ms, h.idx));
                for h in &hs {
                    self.last_seen[h.idx] = Some(h.exit_ms);
                }
                hits = hs;
                interpolated = true;
            }
        }

        if !interpolated {
            if let Some((px, py)) = prev_cursor {
                for (slot, rob) in self.rects.iter().enumerate() {
                    if let Some(r) = rob {
                        if r.contains(px, py) && !r.contains(s.x, s.y) {
                            self.last_seen[slot] = Some(s.t_ms);
                        }
                    }
                }
            }
            for (slot, rob) in self.rects.iter().enumerate() {
                if let Some(r) = rob {
                    if r.contains(s.x, s.y) {
                        self.last_seen[slot] = Some(s.t_ms);
                        hits.push(Hit {
                            idx: slot,
                            enter_ms: s.t_ms,
                            exit_ms: s.t_ms,
                        });
                    }
                }
            }
        }

        self.cursor = Some((s.x, s.y));
        self.last_sample = Some(s);
        hits
    }

    pub fn leave_window(&mut self, now_ms: u32) {
        if let Some((x, y)) = self.cursor {
            for (slot, rob) in self.rects.iter().enumerate() {
                if let Some(r) = rob {
                    if r.contains(x, y) {
                        self.last_seen[slot] = Some(now_ms);
                    }
                }
            }
        }
        self.cursor = None;
        self.last_sample = None;
    }

    /// Fill out with one level per slot (len = highest registered slot + 1).
    /// Overlapping rects (ancestor TouchArea + child ActionButton) both get 1
    /// while the cursor is inside both - matching Slint's real has-hover, where
    /// the ancestor row and the child button are highlighted together.
    pub fn levels_into(&self, now_ms: u32, out: &mut Vec<f32>) {
        out.clear();
        out.resize(self.rects.len(), 0.0);
        for (slot, rob) in self.rects.iter().enumerate() {
            let Some(r) = rob else { continue };
            if let Some((x, y)) = self.cursor {
                if r.contains(x, y) {
                    out[slot] = 1.0;
                    continue;
                }
            }
            if let Some(ls) = self.last_seen[slot] {
                let elapsed = now_ms.wrapping_sub(ls);
                if elapsed < self.fade_ms {
                    out[slot] = 1.0 - elapsed as f32 / self.fade_ms as f32;
                }
            }
        }
    }

    pub fn needs_animation(&self, now_ms: u32) -> bool {
        for (slot, rob) in self.rects.iter().enumerate() {
            let Some(r) = rob else { continue };
            if let Some((x, y)) = self.cursor {
                if r.contains(x, y) {
                    continue; // held at 1; no tick needed
                }
            }
            if let Some(ls) = self.last_seen[slot] {
                if now_ms.wrapping_sub(ls) < self.fade_ms {
                    return true;
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rects() -> [Rect; TAB_COUNT] {
        std::array::from_fn(|i| Rect {
            x: 10.0 + i as f32 * 70.0,
            y: 64.0,
            w: 66.0,
            h: 28.0,
        })
    }

    #[test]
    fn outside_sweep_60ms_hits_all_tabs_in_order_with_gradient() {
        let r = rects();
        let mut t = Trail::new(180);
        assert!(t
            .ingest(
                Sample {
                    t_ms: 1000,
                    x: 0.0,
                    y: 78.0
                },
                &r
            )
            .is_empty());
        let hits = t.ingest(
            Sample {
                t_ms: 1060,
                x: 550.0,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(
            hits.iter().map(|h| h.idx).collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4, 5, 6]
        );
        assert!(hits.windows(2).all(|w| w[0].exit_ms <= w[1].exit_ms));
        let lv = t.levels(1060, &r);
        assert!(lv[0] > 0.0 && lv[6] > 0.9, "lv={lv:?}");
        assert!(lv.windows(2).all(|w| w[0] < w[1]), "lv={lv:?}");
        assert!(t.needs_animation(1060, &r));
        let done = t.levels(1060 + 180, &r);
        assert!(done.iter().all(|&v| v == 0.0), "done={done:?}");
        assert!(!t.needs_animation(1060 + 180, &r));
    }

    #[test]
    fn reverse_sweep_uses_reverse_geometry_order() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 2000,
                x: 550.0,
                y: 78.0,
            },
            &r,
        );
        let hits = t.ingest(
            Sample {
                t_ms: 2060,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(
            hits.iter().map(|h| h.idx).collect::<Vec<_>>(),
            vec![6, 5, 4, 3, 2, 1, 0]
        );
        let lv = t.levels(2060, &r);
        assert!(
            lv[0] > 0.9 && lv.windows(2).all(|w| w[0] > w[1]),
            "lv={lv:?}"
        );
    }

    #[test]
    fn fast_sweep_is_not_delayed_into_a_later_playback_queue() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 3000,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        // Mid-sweep: only tabs crossed so far exist; at 40ms the first tab is
        // already visibly decaying and the just-crossed tab is full.
        t.ingest(
            Sample {
                t_ms: 3040,
                x: 250.0,
                y: 78.0,
            },
            &r,
        );
        let mid = t.levels(3040, &r);
        assert!(
            mid[0] > 0.0
                && mid[0] < mid[1]
                && mid[1] < mid[2]
                && mid[2] < mid[3]
                && mid[3] == 1.0
                && mid[4] == 0.0
                && mid[6] == 0.0,
            "mid={mid:?}"
        );
        let hits = t.ingest(
            Sample {
                t_ms: 3060,
                x: 550.0,
                y: 78.0,
            },
            &r,
        );
        assert!(hits.iter().any(|h| h.idx == 6));
        let lv = t.levels(3060, &r);
        assert!(lv[6] > 0.9 && lv[0] > 0.0, "lv={lv:?}");
        assert!(lv.windows(2).all(|w| w[0] < w[1]), "lv={lv:?}");
    }

    #[test]
    fn dwell_holds_at_one_then_fades_from_observed_departure() {
        let r = rects();
        let mut t = Trail::new(180);
        let c = Sample {
            t_ms: 4000,
            x: 10.0 + 2.0 * 70.0 + 33.0,
            y: 78.0,
        };
        t.ingest(c, &r);
        assert_eq!(t.levels(4400, &r)[2], 1.0);
        // No timer needed while holding the last tab only.
        assert!(!t.needs_animation(4400, &r));
        // Long gap then a sample outside: departure observed now, fade starts now.
        t.ingest(
            Sample {
                t_ms: 4400,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        assert!(t.levels(4400, &r)[2] > 0.99);
        let mid = t.levels(4490, &r)[2];
        assert!(mid > 0.4 && mid < 0.6, "mid={mid}");
        assert_eq!(t.levels(4580, &r)[2], 0.0);
    }

    #[test]
    fn long_gap_does_not_invent_intermediate_tabs() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 5000,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        let hits = t.ingest(
            Sample {
                t_ms: 6000,
                x: 360.0,
                y: 78.0,
            },
            &r,
        ); // tab 5 area
        assert!(hits.iter().all(|h| h.idx == 5), "hits={hits:?}");
        let lv = t.levels(6000, &r);
        assert_eq!(lv[5], 1.0);
        assert!(
            lv.iter().enumerate().all(|(i, &v)| i == 5 || v == 0.0),
            "lv={lv:?}"
        );
    }

    #[test]
    fn leave_window_starts_fade_and_clears_cursor() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 7000,
                x: 10.0 + 70.0 + 33.0,
                y: 78.0,
            },
            &r,
        ); // tab1
        assert_eq!(t.levels(7500, &r)[1], 1.0);
        t.leave_window(7500, &r);
        assert!(t.cursor().is_none());
        assert!(t.levels(7500, &r)[1] > 0.99);
        assert_eq!(t.levels(7680, &r)[1], 0.0);
        assert!(!t.needs_animation(7680, &r));
    }

    #[test]
    fn outside_to_outside_misses_all_tabs() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 8000,
                x: 0.0,
                y: 10.0,
            },
            &r,
        );
        assert!(t
            .ingest(
                Sample {
                    t_ms: 8010,
                    x: 600.0,
                    y: 10.0
                },
                &r
            )
            .is_empty());
        assert!(t.levels(8010, &r).iter().all(|&v| v == 0.0));
    }

    #[test]
    fn back_and_forth_reverses_the_gradient_from_real_exit_times() {
        let r = rects();
        let mut t = Trail::new(180);
        t.ingest(
            Sample {
                t_ms: 10000,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        t.ingest(
            Sample {
                t_ms: 10030,
                x: 550.0,
                y: 78.0,
            },
            &r,
        );
        let fwd = t.levels(10030, &r);
        assert!(fwd.windows(2).all(|w| w[0] < w[1]), "fwd={fwd:?}");
        t.ingest(
            Sample {
                t_ms: 10040,
                x: 550.0,
                y: 78.0,
            },
            &r,
        );
        let hits = t.ingest(
            Sample {
                t_ms: 10070,
                x: 0.0,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(
            hits.iter().map(|h| h.idx).collect::<Vec<_>>(),
            vec![6, 5, 4, 3, 2, 1, 0]
        );
        let back = t.levels(10070, &r);
        assert!(
            back[0] > 0.9 && back.windows(2).all(|w| w[0] > w[1]),
            "back={back:?}"
        );
        assert!(t.needs_animation(10070, &r));
        assert!(!t.needs_animation(10070 + 180, &r));
    }

    fn board_levels(b: &Board, now: u32) -> Vec<f32> {
        let mut v = Vec::new();
        b.levels_into(now, &mut v);
        v
    }

    #[test]
    fn board_dynamic_rect_replacement_and_removal_never_revive_stale_state() {
        let r = rects();
        let mut b = Board::new(180);
        b.set_rect(10, Some(r[0]));
        b.ingest(Sample {
            t_ms: 1000,
            x: 20.0,
            y: 78.0,
        });
        assert_eq!(board_levels(&b, 1000)[10], 1.0);
        // Replace the same slot's rect: new geometry is used by later samples.
        b.set_rect(10, Some(r[1]));
        b.ingest(Sample {
            t_ms: 1010,
            x: 90.0,
            y: 78.0,
        });
        assert_eq!(board_levels(&b, 1010)[10], 1.0);
        // Removing the target clears both rect and last_seen.
        b.set_rect(10, None);
        assert_eq!(board_levels(&b, 1010).get(10).copied().unwrap_or(0.0), 0.0);
        // Re-adding at the same slot must not resurrect the prior trail.
        b.set_rect(10, Some(r[0]));
        assert_eq!(board_levels(&b, 1010)[10], 0.0);
        assert!(!b.needs_animation(1010));
        assert!(b.rect(10).is_some());
    }

    #[test]
    fn board_overlap_ancestor_and_child_both_hit_then_fade() {
        let mut b = Board::new(180);
        b.set_rect(
            1,
            Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 200.0,
                h: 50.0,
            }),
        );
        b.set_rect(
            2,
            Some(Rect {
                x: 50.0,
                y: 10.0,
                w: 40.0,
                h: 30.0,
            }),
        );
        let first = b.ingest(Sample {
            t_ms: 1000,
            x: 70.0,
            y: 20.0,
        });
        let ids: Vec<_> = first.iter().map(|h| h.idx).collect();
        assert!(ids.contains(&1) && ids.contains(&2), "hits={first:?}");
        let lv = board_levels(&b, 1000);
        assert_eq!((lv[1], lv[2]), (1.0, 1.0));
        // Leaving both: child exits before its ancestor.
        let hits = b.ingest(Sample {
            t_ms: 1100,
            x: 300.0,
            y: 20.0,
        });
        assert_eq!(hits.iter().map(|h| h.idx).collect::<Vec<_>>(), vec![2, 1]);
        let lv = board_levels(&b, 1100);
        assert!(lv[2] > 0.0 && lv[1] > 0.0 && lv[1] > lv[2], "lv={lv:?}");
        let lv = board_levels(&b, 1280);
        assert_eq!((lv[1], lv[2]), (0.0, 0.0));
        assert!(!b.needs_animation(1280));
    }

    #[test]
    fn board_multi_target_path_is_ordered_with_index_slots_and_times() {
        let r = rects();
        let mut b = Board::new(180);
        for i in 0..7 {
            b.set_rect(20 + i, Some(r[i]));
        }
        b.ingest(Sample {
            t_ms: 2000,
            x: 0.0,
            y: 78.0,
        });
        let hits = b.ingest(Sample {
            t_ms: 2060,
            x: 550.0,
            y: 78.0,
        });
        assert_eq!(
            hits.iter().map(|h| h.idx).collect::<Vec<_>>(),
            vec![20, 21, 22, 23, 24, 25, 26]
        );
        let lv = board_levels(&b, 2060);
        assert!(lv[20] > 0.0 && lv[26] > 0.9);
        assert!(
            lv[20] < lv[21]
                && lv[21] < lv[22]
                && lv[22] < lv[23]
                && lv[23] < lv[24]
                && lv[24] < lv[25]
                && lv[25] < lv[26]
        );
        assert!(b.needs_animation(2060));
        assert!(!b.needs_animation(2240));
    }

    #[test]
    fn same_tab_samples_only_move_last_seen_forward() {
        let r = rects();
        let mut t = Trail::new(180);
        let x = 10.0 + 33.0;
        t.ingest(
            Sample {
                t_ms: 9000,
                x: x - 5.0,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(t.last_seen(0), Some(9000));
        t.ingest(
            Sample {
                t_ms: 9020,
                x: x,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(t.last_seen(0), Some(9020));
        t.ingest(
            Sample {
                t_ms: 9050,
                x: x + 5.0,
                y: 78.0,
            },
            &r,
        );
        assert_eq!(t.last_seen(0), Some(9050));
        // Single tab at a time in the returned hit list.
        let hits = t.ingest(
            Sample {
                t_ms: 9060,
                x: x + 6.0,
                y: 78.0,
            },
            &r,
        );
        assert!(hits.iter().all(|h| h.idx == 0));
    }

    #[test]
    fn board_set_rect_rejects_non_finite_geometry_and_overflowing_slot() {
        let mut b = Board::new(180);
        b.set_rect(
            0,
            Some(Rect {
                x: f32::NAN,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            }),
        );
        assert!(b.rect(0).is_none());
        b.set_rect(
            0,
            Some(Rect {
                x: 0.0,
                y: 0.0,
                w: f32::INFINITY,
                h: 10.0,
            }),
        );
        assert!(b.rect(0).is_none());
        b.set_rect(
            0,
            Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: f32::NAN,
            }),
        );
        assert!(b.rect(0).is_none());
        // Must not panic or try to resize giant vectors on usize::MAX.
        b.set_rect(
            usize::MAX,
            Some(Rect {
                x: 0.0,
                y: 0.0,
                w: 10.0,
                h: 10.0,
            }),
        );
        assert!(b.rect(0).is_none());
        assert!(b.rect(usize::MAX).is_none());
        b.set_rect(
            0,
            Some(Rect {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }),
        );
        assert!(b.rect(0).is_some());
    }
}
