//! Calibrated iTunes 7 Cover Flow 3D projection and kinetic physics.
//! 1:1 port of `src/coverFlowGeometry.mjs`.

pub const FLOW_SPRING_STIFFNESS: f32 = 135.0;
pub const FLOW_SPRING_DAMPING: f32 = 24.0;
pub const FLOW_SPRING_MASS: f32 = 1.0;

pub const FLOW_FIRST: f32 = 0.91;
pub const FLOW_STEP: f32 = 0.18;
pub const FLOW_DEPTH: f32 = 0.60;
pub const FLOW_FAN_ANGLE_DEG: f32 = 60.0;
pub const FLOW_PERSPECTIVE: f32 = 1.92;
pub const FLOW_VANISH_Y: f32 = 0.16;

pub const FLOW_DECELERATION_RATE: f32 = 0.95;
pub const FLOW_DECELERATION_MULTIPLIER: f32 = 30.0;

const DEG_TO_RAD: f32 = std::f32::consts::PI / 180.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoverGeometry {
    pub x: f32,
    pub pivot: f32,
    pub angle_deg: f32,
    pub depth: f32,
    pub opacity: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedCorner {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProjectedQuad {
    pub top_left: ProjectedCorner,
    pub top_right: ProjectedCorner,
    pub bottom_left: ProjectedCorner,
    pub bottom_right: ProjectedCorner,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CoastPlan {
    pub target: usize,
    pub duration_secs: f32,
    pub distance: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct VelocitySample {
    pub t_ms: f64,
    pub x: f32,
}

#[inline]
pub fn clamp_index(index: isize, length: usize) -> usize {
    if length == 0 {
        return 0;
    }
    index.clamp(0, (length - 1) as isize) as usize
}

#[inline]
pub fn clamp_pos(pos: f32, length: usize) -> f32 {
    if length <= 1 {
        return 0.0;
    }
    pos.clamp(0.0, (length - 1) as f32)
}

pub fn flow_responsive_spread(stage_width: f32, size: f32, count: usize, reduced_motion: bool) -> f32 {
    if reduced_motion
        || count < 9
        || !stage_width.is_finite()
        || !size.is_finite()
        || size <= 0.0
    {
        return 1.0;
    }
    let side_inset = (stage_width * 0.035).clamp(32.0, 60.0);
    let goal = (stage_width / 2.0 - side_inset) / size;
    let angle = FLOW_FAN_ANGLE_DEG * DEG_TO_RAD;
    let outside_x = angle.cos() / 2.0;
    let outside_z = -FLOW_DEPTH + angle.sin() / 2.0;
    let divisor = 1.0 - outside_z / FLOW_PERSPECTIVE;
    let target_world_center = goal * divisor - outside_x;
    let step = (target_world_center - FLOW_FIRST) / 3.0;
    (step / FLOW_STEP).clamp(1.0, 4.0)
}

#[inline]
pub fn flow_pixels_per_cover(size: f32, reduced_motion: bool) -> f32 {
    (size * if reduced_motion { 1.06 } else { 0.55 }).max(1.0)
}

#[inline]
fn center_distance(a: f32, spread: f32) -> f32 {
    let step = FLOW_STEP * spread;
    if a >= 1.0 {
        FLOW_FIRST + (a - 1.0) * step
    } else {
        0.90 * a + (0.93 - step) * a * a + (step - 0.92) * a * a * a
    }
}

#[inline]
fn depth_distance(a: f32) -> f32 {
    if a >= 1.0 {
        FLOW_DEPTH
    } else {
        FLOW_DEPTH * a * a * (3.0 - 2.0 * a)
    }
}

pub fn flow_cover_geometry(distance: f32, size: f32, reduced_motion: bool, spread: f32) -> CoverGeometry {
    let a = distance.abs();
    let near = a.min(1.0);
    let side = if distance == 0.0 {
        0.0
    } else {
        distance.signum()
    };
    CoverGeometry {
        x: if reduced_motion {
            distance * size * 1.06
        } else {
            side * size * center_distance(a, spread)
        },
        pivot: 50.0,
        angle_deg: if reduced_motion || near == 0.0 {
            0.0
        } else {
            -side * (2.0 * near - near * near) * FLOW_FAN_ANGLE_DEG
        },
        depth: if reduced_motion || a == 0.0 {
            0.0
        } else {
            -size * depth_distance(a)
        },
        opacity: (5.0 - a).clamp(0.0, 1.0),
    }
}

/// Projects the 4 corners of a cover at `distance` from center in pixels relative
/// to the center cover's center.
pub fn flow_projected_corners(distance: f32, size: f32, reduced_motion: bool, spread: f32) -> ProjectedQuad {
    let g = flow_cover_geometry(distance, size, reduced_motion, spread);
    let theta = g.angle_deg * DEG_TO_RAD;
    let perspective = FLOW_PERSPECTIVE * size;
    let vanish = FLOW_VANISH_Y * size;
    let cos_t = theta.cos();
    let sin_t = theta.sin();

    let project = |xx: f32, yy: f32| -> ProjectedCorner {
        let world_x = g.x + cos_t * xx;
        let world_z = g.depth - sin_t * xx;
        let scale = if reduced_motion {
            1.0
        } else {
            1.0 / (1.0 - world_z / perspective).max(0.05)
        };
        let x = world_x * scale;
        let y = if reduced_motion {
            yy
        } else {
            vanish + (yy - vanish) * scale
        };
        ProjectedCorner { x, y, scale }
    };

    let h = size * 0.5;
    ProjectedQuad {
        top_left: project(-h, -h),
        top_right: project(h, -h),
        bottom_left: project(-h, h),
        bottom_right: project(h, h),
    }
}

#[inline]
fn projected_center(distance: f32, spread: f32) -> f32 {
    let g = flow_cover_geometry(distance, 1.0, false, spread);
    g.x / (1.0 - g.depth / FLOW_PERSPECTIVE).max(0.05)
}

pub fn flow_index_at(
    x: f32,
    stage_width: f32,
    size: f32,
    position: f32,
    length: usize,
    reduced_motion: bool,
    spread: f32,
) -> usize {
    if length == 0 {
        return 0;
    }
    let offset = x - stage_width * 0.5;
    if reduced_motion {
        return clamp_index((position + offset / (size * 1.06)).round() as isize, length);
    }
    let target = offset / size.max(1.0);
    let mut nearest = 0usize;
    let mut nearest_dist = f32::INFINITY;
    for idx in 0..length {
        let d = (projected_center(idx as f32 - position, spread) - target).abs();
        if d < nearest_dist {
            nearest_dist = d;
            nearest = idx;
        }
    }
    nearest
}

pub fn flow_wheel_target(
    position: f32,
    target: Option<f32>,
    delta_pixels: f32,
    pixels_per_cover: f32,
    count: usize,
) -> f32 {
    if count == 0 || pixels_per_cover <= 0.0 || !delta_pixels.is_finite() {
        return 0.0;
    }
    let base = target.unwrap_or(position);
    clamp_pos(base + delta_pixels / pixels_per_cover, count)
}

#[inline]
pub fn flow_wheel_ease(position: f32, target: f32, delta_time_ms: f32) -> f32 {
    let elapsed = delta_time_ms.clamp(0.0, 48.0);
    position + (target - position) * (1.0 - (-elapsed / 75.0).exp())
}

pub fn flow_drag(position: f32, delta_x: f32, album_width: f32, length: usize) -> f32 {
    if album_width <= 0.0 || length <= 1 {
        return position;
    }
    let delta = -delta_x / album_width;
    let next = position + delta;
    let max_idx = (length - 1) as f32;
    if next < 0.0 || next > max_idx {
        position + delta / 3.0
    } else {
        next
    }
}

#[inline]
pub fn flow_ease_out(progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    1.0 - (1.0 - t) * (1.0 - t)
}

pub fn flow_coast_plan(position: f32, velocity: f32, length: usize) -> CoastPlan {
    let speed = velocity.abs();
    let distance = velocity / (2.0 * FLOW_DECELERATION_MULTIPLIER * (1.0 - FLOW_DECELERATION_RATE));
    let target = clamp_index((position + distance).round() as isize, length);
    let travel = target as f32 - position;
    let follows_velocity = travel * velocity > 0.0 && speed > 0.01;
    let duration_secs = if follows_velocity {
        (2.0 * travel.abs() / speed).clamp(0.12, 0.70)
    } else {
        (0.10 + travel.abs() * 0.20).clamp(0.10, 0.20)
    };
    CoastPlan {
        target,
        duration_secs,
        distance,
    }
}

pub fn flow_release_velocity(
    samples: &[VelocitySample],
    released_at_ms: f64,
    pixels_per_cover: f32,
) -> f32 {
    if samples.is_empty() || pixels_per_cover <= 0.0 {
        return 0.0;
    }
    let last = samples[samples.len() - 1];
    let first = samples
        .iter()
        .find(|s| s.t_ms >= last.t_ms - 120.0)
        .copied()
        .unwrap_or(samples[0]);
    let elapsed = last.t_ms - first.t_ms;
    if elapsed <= 0.0 {
        return 0.0;
    }
    let measured = -((last.x - first.x) as f64) * 1000.0 / elapsed.max(16.0) / pixels_per_cover as f64;
    let idle = (released_at_ms - last.t_ms).max(0.0);
    let velocity = measured * (-idle / 85.0).exp();
    (velocity as f32).clamp(-20.0, 20.0)
}

#[inline]
pub fn flow_visible_range(center: usize, count: usize) -> std::ops::Range<usize> {
    if count == 0 {
        return 0..0;
    }
    let start = center.saturating_sub(7);
    let end = (center + 8).min(count);
    start..end
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_cover_and_first_neighbor_match_itunes_reference() {
        let center = flow_cover_geometry(0.0, 1.0, false, 1.0);
        assert_eq!(center.x, 0.0);
        assert_eq!(center.angle_deg, 0.0);
        assert_eq!(center.depth, 0.0);
        assert_eq!(center.opacity, 1.0);

        let right = flow_cover_geometry(1.0, 1.0, false, 1.0);
        assert!((right.x - FLOW_FIRST).abs() < 1e-4);
        assert!((right.angle_deg + FLOW_FAN_ANGLE_DEG).abs() < 1e-4);
        assert!((right.depth + FLOW_DEPTH).abs() < 1e-4);

        let quad = flow_projected_corners(1.0, 1.0, false, 1.0);
        assert!(quad.top_right.scale > quad.top_left.scale);
        assert!(quad.bottom_right.y > quad.bottom_left.y);
    }

    #[test]
    fn drag_coast_and_hit_testing_behave_smoothly() {
        assert!((flow_drag(0.0, 90.0, 180.0, 10) - (-0.5 / 3.0)).abs() < 1e-4);
        assert_eq!(flow_index_at(500.0, 1000.0, 220.0, 4.0, 10, false, 1.0), 4);
        let plan = flow_coast_plan(2.0, 6.0, 10);
        assert_eq!(plan.target, 4);
        assert!((0.12..=0.70).contains(&plan.duration_secs));
        assert!((flow_ease_out(0.0) - 0.0).abs() < 1e-6);
        assert!((flow_ease_out(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn trackpad_high_rate_deltas_advance_without_starvation() {
        let count = 20;
        let pixels_per_cover = flow_pixels_per_cover(280.0, false);
        let mut pos = 5.0f32;
        let mut target: Option<f32> = None;
        // 30 Precision Touchpad packets: -0.25 lines * 34px = +8.5px forward every 8ms
        for _ in 0..30 {
            let dominant = -0.25 * 34.0;
            target = Some(flow_wheel_target(pos, target, -dominant, pixels_per_cover, count));
            pos = flow_wheel_ease(pos, target.unwrap(), 8.0);
        }
        assert!(
            pos - 5.0 > 1.0,
            "expected trackpad swipe to advance > 1 cover over 240ms, moved {}",
            pos - 5.0
        );
        let snapped = target.unwrap().round().clamp(0.0, (count - 1) as f32);
        for _ in 0..40 {
            pos = flow_wheel_ease(pos, snapped, 16.0);
        }
        assert!((pos - snapped).abs() < 0.02, "expected clean settle at {snapped}, got {pos}");
    }
}
