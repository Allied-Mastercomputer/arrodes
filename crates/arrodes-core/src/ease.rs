//! How something moves from one place to another: quick at first and gentle at the end.

/// The curve of a movement, given as the two inner points of a cubic curve from 0, 0 to 1, 1, the way design tokens write it.
/// Takes how much of the time is over and returns how much of the way is done, both from 0 to 1.
#[must_use]
pub fn along([x1, y1, x2, y2]: [f32; 4], time: f32) -> f32 {
    let time = time.clamp(0.0, 1.0);
    let at = |a: f32, b: f32, t: f32| {
        let rest = 1.0 - t;
        3.0 * rest * rest * t * a + 3.0 * rest * t * t * b + t * t * t
    };
    // the curve never goes back in time, so the place in it is found by halving
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..24 {
        let middle = f32::midpoint(low, high);
        if at(x1, x2, middle) < time {
            low = middle;
        } else {
            high = middle;
        }
    }
    at(y1, y2, f32::midpoint(low, high))
}

#[cfg(test)]
mod tests {
    use super::*;

    const EASE_OUT: [f32; 4] = [0.25, 0.46, 0.45, 0.94];

    #[test]
    fn a_movement_begins_and_ends_where_it_should() {
        assert!(along(EASE_OUT, 0.0).abs() < 0.001 && (along(EASE_OUT, 1.0) - 1.0).abs() < 0.001);
        assert!((along(EASE_OUT, 7.0) - 1.0).abs() < 0.001);
    }

    #[test]
    fn it_is_quick_at_first_and_never_turns_back() {
        assert!(along(EASE_OUT, 0.3) > 0.4);
        let way: Vec<f32> = (0..=20_u8).map(|i| along(EASE_OUT, f32::from(i) / 20.0)).collect();
        assert!(way.windows(2).all(|two| two[0] < two[1]), "{way:?}");
    }

    #[test]
    fn a_straight_curve_is_a_steady_movement() {
        assert!((along([0.0, 0.0, 1.0, 1.0], 0.5) - 0.5).abs() < 0.001);
    }
}
