//! The Changes view's split: the top part's share of the height.

pub const DEFAULT: f64 = 0.55;
const MIN: f64 = 0.15;
const MAX: f64 = 0.85;

/// A saved or dragged share, kept between 15% and 85%. Nothing saved (0) or not a number gives the default.
pub fn clamp(share: f64) -> f64 {
    if share.is_nan() || share == 0.0 {
        DEFAULT
    } else {
        share.clamp(MIN, MAX)
    }
}

/// The share under the pointer, `y` from the top of a part `height` tall.
pub fn at(y: f64, height: f64) -> f64 {
    if height <= 0.0 {
        DEFAULT
    } else {
        (y / height).clamp(MIN, MAX)
    }
}

pub fn percent(share: f64) -> i32 {
    (share * 100.0).round() as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_saved_starts_at_55() {
        assert_eq!(clamp(0.0), 0.55);
        assert_eq!(clamp(f64::NAN), 0.55);
        assert_eq!(percent(clamp(0.0)), 55);
    }

    #[test]
    fn a_share_stays_between_15_and_85() {
        assert_eq!(clamp(0.05), 0.15);
        assert_eq!(clamp(0.95), 0.85);
        assert_eq!(clamp(0.4), 0.4);
        assert_eq!(at(10.0, 400.0), 0.15);
        assert_eq!(at(390.0, 400.0), 0.85);
        assert_eq!(at(200.0, 400.0), 0.5);
        assert_eq!(at(5.0, 0.0), 0.55);
    }
}
