//! One "light" scale (0.0 darkest ..= 1.0 brightest) that hides the monitor's
//! brightness/contrast split. Dimming lowers brightness first; once brightness
//! is 0 it lowers contrast, down to `darkest_contrast`. That goes darker than
//! the monitor's own minimum. Brightening runs the same path in reverse.

#[derive(Clone, Copy, Debug)]
pub struct LightScale {
    pub normal_contrast: u32,
    pub darkest_contrast: u32,
}

impl LightScale {
    /// Position in "steps": brightness above 0, negative contrast steps below it.
    fn key(&self, b: u32, c: u32) -> i32 {
        if b == 0 { c as i32 - self.normal_contrast as i32 } else { b as i32 }
    }

    fn lowest(&self) -> f64 {
        self.key(0, self.darkest_contrast.min(self.normal_contrast)) as f64
    }

    /// Brightness and contrast for a light level.
    pub fn to_monitor(&self, light: f64) -> (u32, u32) {
        let lo = self.lowest();
        let k = (lo + light.clamp(0.0, 1.0) * (100.0 - lo)).round() as i32;
        if k < 0 {
            (0, (self.normal_contrast as i32 + k).max(0) as u32)
        } else {
            (k as u32, self.normal_contrast)
        }
    }

    /// Light level for the monitor's brightness and contrast.
    pub fn from_monitor(&self, b: u32, c: u32) -> f64 {
        let lo = self.lowest();
        ((self.key(b, c) as f64 - lo) / (100.0 - lo)).clamp(0.0, 1.0)
    }
}

/// The next mark on a grid of `step`-sized marks (0.05 = every 5%) above
/// (step > 0) or below (step < 0) `light`. A value within a hair of a mark
/// counts as on it, since the monitor can't hit every mark exactly.
pub fn step(light: f64, step: f64) -> f64 {
    let size = step.abs();
    if size <= 0.0 {
        return light;
    }
    let mut g = light / size;
    if (g - g.round()).abs() < 0.15 {
        g = g.round();
    }
    let n = if step > 0.0 { g.floor() + 1.0 } else { g.ceil() - 1.0 };
    (n * size).clamp(0.0, 1.0)
}

/// Round to the nearest `size` mark (sliders move in whole steps).
pub fn snap(light: f64, size: f64) -> f64 {
    ((light / size).round() * size).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: LightScale = LightScale { normal_contrast: 50, darkest_contrast: 20 };

    #[test]
    fn ends_of_the_scale() {
        assert_eq!(S.to_monitor(0.0), (0, 20));
        assert_eq!(S.to_monitor(1.0), (100, 50));
        assert_eq!(S.from_monitor(0, 20), 0.0);
        assert_eq!(S.from_monitor(100, 50), 1.0);
    }

    #[test]
    fn contrast_goes_first_below_brightness_zero() {
        // 30 contrast steps + 100 brightness steps = 130; 30/130 = brightness 0, normal contrast.
        assert_eq!(S.to_monitor(30.0 / 130.0), (0, 50));
        assert_eq!(S.to_monitor(15.0 / 130.0), (0, 35));
        assert_eq!(S.to_monitor(60.0 / 130.0), (30, 50));
    }

    #[test]
    fn round_trips() {
        for b in [0, 1, 30, 99, 100] {
            let v = S.from_monitor(b, 50);
            assert_eq!(S.to_monitor(v), (b, 50));
        }
        for c in 20..=50 {
            assert_eq!(S.to_monitor(S.from_monitor(0, c)), (0, c));
        }
    }

    #[test]
    fn clamps_out_of_range() {
        assert_eq!(S.to_monitor(-1.0), (0, 20));
        assert_eq!(S.to_monitor(2.0), (100, 50));
        assert_eq!(S.from_monitor(0, 5), 0.0);
    }

    #[test]
    fn steps_land_on_five_percent_marks() {
        let near = |a: f64, b: f64| (a - b).abs() < 1e-9;
        assert!(near(step(0.46, 0.05), 0.50));
        assert!(near(step(0.46, -0.05), 0.45));
        assert!(near(step(0.50, 0.05), 0.55));
        assert!(near(step(0.0, -0.05), 0.0));
        assert!(near(step(1.0, 0.05), 1.0));
        // The monitor can only show 7/130 = 5.4% for "5%": that still counts as 5%.
        let five = S.from_monitor(S.to_monitor(0.05).0, S.to_monitor(0.05).1);
        assert!(near(step(five, 0.05), 0.10));
        assert!(near(step(five, -0.05), 0.0));
        // Every step from 0 to 100 shows a round number.
        let mut v = 0.0;
        for _ in 0..20 {
            let (b, c) = S.to_monitor(step(v, 0.05));
            v = S.from_monitor(b, c);
            assert_eq!((v * 100.0).round() as i32 % 5, 0, "{v}");
        }
        assert!(near(snap(0.47, 0.05), 0.45));
    }
}
