use gpui::{ScrollDelta, ScrollEvent, ScrollHandle, UniformListScrollHandle, Window, point, px};
use std::time::Instant;

/// Smooth vsync-driven scroll state providing gliding inertia for mouse wheel
/// detent scrolling and crisp responsive smoothing for precision touchpads.
#[derive(Debug, Clone)]
pub struct SmoothScrollState {
    target_y: f32,
    active: bool,
    last_tick: Option<Instant>,
    is_precise: bool,
}

impl Default for SmoothScrollState {
    fn default() -> Self {
        Self::new()
    }
}

impl SmoothScrollState {
    pub const fn new() -> Self {
        Self {
            target_y: 0.0,
            active: false,
            last_tick: None,
            is_precise: false,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn target_y(&self) -> f32 {
        self.target_y
    }

    /// Process a scroll wheel or touchpad event and queue smooth gliding motion.
    /// Returns `true` if the event carried a vertical scroll component we handled.
    pub fn handle_wheel(
        &mut self,
        ev: &ScrollEvent,
        handle: &ScrollHandle,
        _window: &mut Window,
    ) -> bool {
        let line_h = 42.0f32;
        let dy = match ev.delta {
            ScrollDelta::Lines(p) => {
                if p.y.abs() < 1e-4 {
                    return false;
                }
                // Matches Chromium/Electron ~126px per 3-line mouse wheel detent.
                p.y * line_h
            }
            ScrollDelta::Pixels(p) => {
                let px_y = f32::from(p.y);
                let px_x = f32::from(p.x);
                if px_x.abs() > px_y.abs() * 1.35 || px_y.abs() < 0.05 {
                    return false;
                }
                px_y
            }
        };

        let cur_y = f32::from(handle.offset().y);
        let max_y = f32::from(handle.max_offset().y).max(0.0);
        if max_y <= 0.5 && cur_y.abs() <= 0.5 {
            return false;
        }

        self.apply_delta(dy, cur_y, max_y, ev.delta.precise(), Instant::now());
        // Caller triggers `cx.notify()`; `tick()` + `window.on_next_frame()` drive smooth frames safely.
        true
    }

    /// Pure delta update separated for unit testing.
    pub fn apply_delta(
        &mut self,
        dy: f32,
        cur_y: f32,
        max_y: f32,
        is_precise: bool,
        now: Instant,
    ) {
        let base = if self.active { self.target_y } else { cur_y };
        let clamped_max = max_y.max(0.0);
        self.target_y = (base + dy).clamp(-clamped_max, 0.0);
        self.is_precise = is_precise;
        self.active = (self.target_y - cur_y).abs() >= 0.35;
        if self.active {
            self.last_tick = Some(now);
        } else {
            self.last_tick = None;
        }
    }

    /// Advance the smooth scroll animation for one frame.
    /// Returns `true` if still animating and another frame was requested.
    pub fn tick(&mut self, handle: &ScrollHandle, window: &mut Window) -> bool {
        if !self.active {
            return false;
        }
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32())
            .unwrap_or(1.0 / 60.0)
            .clamp(0.001, 0.05);
        self.last_tick = Some(now);

        let cur = handle.offset();
        let cur_y = f32::from(cur.y);
        let max_y = f32::from(handle.max_offset().y).max(0.0);
        let next_y = self.step(cur_y, max_y, dt);
        handle.set_offset(point(cur.x, px(next_y)));
        let _ = window;
        self.active
    }

    /// Pure exponential glide step separated for unit testing.
    pub fn step(&mut self, cur_y: f32, max_y: f32, dt: f32) -> f32 {
        let clamped_max = max_y.max(0.0);
        self.target_y = self.target_y.clamp(-clamped_max, 0.0);
        let k = if self.is_precise { 28.0 } else { 14.0 };
        let alpha = 1.0 - (-k * dt.clamp(0.001, 0.05)).exp();
        let next_y = cur_y + (self.target_y - cur_y) * alpha;
        if (self.target_y - next_y).abs() < 0.35 {
            self.active = false;
            self.last_tick = None;
            self.target_y
        } else {
            next_y
        }
    }

    /// Immediately jump scroll position to top and stop any glide.
    pub fn reset(&mut self, handle: &ScrollHandle) {
        self.target_y = 0.0;
        self.active = false;
        self.last_tick = None;
        handle.set_offset(point(px(0.0), px(0.0)));
    }
}

/// Access the underlying `ScrollHandle` of a `UniformListScrollHandle`.
pub fn uniform_base_handle(ul: &UniformListScrollHandle) -> ScrollHandle {
    ul.0.borrow().base_handle.clone()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn smooth_scroll_clamps_and_converges_monotonically() {
        let mut s = SmoothScrollState::new();
        let t0 = Instant::now();

        // Scroll down past max_y=500 -> clamped to -500
        s.apply_delta(-800.0, 0.0, 500.0, false, t0);
        assert!(s.is_active());
        assert_eq!(s.target_y(), -500.0);

        // Scroll up past 0 -> clamped to 0
        s.apply_delta(900.0, -250.0, 500.0, false, t0);
        assert_eq!(s.target_y(), 0.0);

        // Typical mouse wheel notch (-3 lines * 42px = -126px)
        let mut s2 = SmoothScrollState::new();
        s2.apply_delta(-126.0, 0.0, 1000.0, false, t0);
        let mut pos = 0.0f32;
        let mut prev = 0.0f32;
        for _ in 0..120 {
            if !s2.is_active() {
                break;
            }
            pos = s2.step(pos, 1000.0, 1.0 / 60.0);
            assert!(pos <= prev, "must glide monotonically downward");
            assert!(pos >= -126.0, "must not overshoot target");
            prev = pos;
        }
        assert!(!s2.is_active(), "must snap and stop after settling");
        assert!((pos - (-126.0)).abs() < 1e-3);

        // Precision touchpad settles faster than mouse wheel detent
        let mut sw = SmoothScrollState::new();
        let mut sp = SmoothScrollState::new();
        sw.apply_delta(-100.0, 0.0, 1000.0, false, t0);
        sp.apply_delta(-100.0, 0.0, 1000.0, true, t0 + Duration::from_millis(16));
        let w1 = sw.step(0.0, 1000.0, 1.0 / 60.0);
        let p1 = sp.step(0.0, 1000.0, 1.0 / 60.0);
        assert!(p1 < w1, "precision trackpad should be snappier than detent wheel");
    }
}
