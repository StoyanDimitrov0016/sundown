//! Just enough SVG path support to draw outline icons: flatten a path
//! (M, L, H, V, A; absolute or relative) into polylines, then measure how much
//! of a pixel a round-capped stroke along them covers.

pub type Lines = Vec<Vec<(f64, f64)>>;

/// Coverage (0..1) of pixel (x, y) in an `size`-px image by a `width`-unit stroke
/// along `lines`, drawn on a `grid`-unit square (24 for Lucide).
pub fn stroke(lines: &Lines, grid: f64, width: f64, x: f64, y: f64, size: f64) -> f64 {
    let k = grid / size; // units per pixel
    let (u, v) = ((x + 0.5) * k, (y + 0.5) * k);
    let mut best = f64::MAX;
    for l in lines {
        for w in l.windows(2) {
            let (a, b) = (w[0], w[1]);
            let (px, py, bx, by) = (u - a.0, v - a.1, b.0 - a.0, b.1 - a.1);
            let len = bx * bx + by * by;
            let h = if len > 0.0 { ((px * bx + py * by) / len).clamp(0.0, 1.0) } else { 0.0 };
            best = best.min(((px - bx * h).powi(2) + (py - by * h).powi(2)).sqrt());
        }
    }
    ((width / 2.0 - best) / k + 0.5).clamp(0.0, 1.0)
}

/// Turn an SVG path (M/m, L/l, V/v, H/h, A/a only) into polylines.
pub fn flatten(d: &str) -> Lines {
    // tokens: command letters and numbers ("1-2.33", "-12.77.04" split correctly)
    let mut toks: Vec<Result<char, f64>> = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, toks: &mut Vec<Result<char, f64>>| {
        if !num.is_empty() {
            toks.push(Err(num.parse().unwrap_or(0.0)));
            num.clear();
        }
    };
    for ch in d.chars() {
        match ch {
            c if c.is_ascii_alphabetic() => { flush(&mut num, &mut toks); toks.push(Ok(c)); }
            '-' => { flush(&mut num, &mut toks); num.push('-'); }
            '.' if num.contains('.') => { flush(&mut num, &mut toks); num.push('.'); }
            c if c.is_ascii_digit() || c == '.' => num.push(c),
            _ => flush(&mut num, &mut toks),
        }
    }
    flush(&mut num, &mut toks);

    let mut out: Lines = Vec::new();
    let (mut cx, mut cy) = (0.0f64, 0.0f64);
    let mut cmd = 'M';
    let mut i = 0;
    let take = |i: &mut usize, n: usize| -> Option<Vec<f64>> {
        let v: Vec<f64> = toks.get(*i..*i + n)?.iter().map(|t| t.err()).collect::<Option<_>>()?;
        *i += n;
        Some(v)
    };
    while i < toks.len() {
        if let Ok(c) = toks[i] {
            cmd = c;
            i += 1;
        }
        let rel = cmd.is_ascii_lowercase();
        let (ox, oy) = if rel { (cx, cy) } else { (0.0, 0.0) };
        match cmd.to_ascii_uppercase() {
            'M' => {
                let Some(p) = take(&mut i, 2) else { break };
                cx = ox + p[0];
                cy = oy + p[1];
                out.push(vec![(cx, cy)]);
                cmd = if rel { 'l' } else { 'L' }; // more pairs = lines
            }
            'L' => {
                let Some(p) = take(&mut i, 2) else { break };
                cx = ox + p[0];
                cy = oy + p[1];
                out.last_mut().unwrap().push((cx, cy));
            }
            'V' => {
                let Some(p) = take(&mut i, 1) else { break };
                cy = oy + p[0];
                out.last_mut().unwrap().push((cx, cy));
            }
            'H' => {
                let Some(p) = take(&mut i, 1) else { break };
                cx = ox + p[0];
                out.last_mut().unwrap().push((cx, cy));
            }
            'A' => {
                let Some(p) = take(&mut i, 7) else { break };
                let (x1, y1) = (ox + p[5], oy + p[6]);
                arc(out.last_mut().unwrap(), (cx, cy), (x1, y1), p[0], p[3] != 0.0, p[4] != 0.0);
                cx = x1;
                cy = y1;
            }
            _ => break,
        }
    }
    out
}

/// Circular SVG arc from p0 to p1 (radius r), appended as points.
fn arc(line: &mut Vec<(f64, f64)>, p0: (f64, f64), p1: (f64, f64), r: f64, large: bool, sweep: bool) {
    use std::f64::consts::PI;
    let (hx, hy) = ((p0.0 - p1.0) / 2.0, (p0.1 - p1.1) / 2.0);
    let d2 = hx * hx + hy * hy;
    let r = r.max(d2.sqrt());
    let mut coef = ((r * r - d2) / d2).max(0.0).sqrt();
    if large == sweep {
        coef = -coef;
    }
    let (ccx, ccy) = (coef * hy + (p0.0 + p1.0) / 2.0, -coef * hx + (p0.1 + p1.1) / 2.0);
    let t0 = (p0.1 - ccy).atan2(p0.0 - ccx);
    let mut dt = (p1.1 - ccy).atan2(p1.0 - ccx) - t0;
    if sweep && dt < 0.0 { dt += 2.0 * PI; }
    if !sweep && dt > 0.0 { dt -= 2.0 * PI; }
    let n = ((dt.abs() * r * 3.0).ceil() as usize).max(4);
    for k in 1..=n {
        let t = t0 + dt * k as f64 / n as f64;
        line.push((ccx + r * t.cos(), ccy + r * t.sin()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-6 && (a.1 - b.1).abs() < 1e-6
    }

    #[test]
    fn lines_and_implicit_repeats() {
        let l = flatten("m9 18 6-6-6-6");
        assert_eq!(l.len(), 1);
        assert!(near(l[0][1], (15.0, 12.0)) && near(l[0][2], (9.0, 6.0)));
        let v = flatten("M12 2v10");
        assert!(near(v[0][1], (12.0, 12.0)));
    }

    #[test]
    fn glued_numbers_split() {
        // "-12.77.04" is -12.77 then 0.04
        let l = flatten("M18.4 6.6a9 9 0 1 1-12.77.04");
        assert!(near(*l[0].last().unwrap(), (18.4 - 12.77, 6.64)));
    }

    #[test]
    fn full_circle_from_two_arcs_stays_on_radius() {
        let l = flatten("M15 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0");
        for &(x, y) in &l[0] {
            assert!((((x - 12.0).powi(2) + (y - 12.0).powi(2)).sqrt() - 3.0).abs() < 1e-6);
        }
        assert!(near(*l[0].last().unwrap(), (15.0, 12.0)));
    }

    #[test]
    fn stroke_covers_the_line_and_not_far_away() {
        let l = flatten("M0 12h24");
        // 24-px image: 1 px per unit, 2-unit stroke centred on y = 12.
        assert_eq!(stroke(&l, 24.0, 2.0, 5.0, 11.5 - 0.5, 24.0), 1.0);
        assert_eq!(stroke(&l, 24.0, 2.0, 5.0, 3.0, 24.0), 0.0);
    }
}
