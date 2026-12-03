use serde::Deserialize;

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(try_from = "String")]
pub struct Rgb(pub [f32; 3]);

impl TryFrom<String> for Rgb {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let invalid = || format!("{text:?} is not a \"#rrggbb\" color");
        let hex = text.strip_prefix('#').filter(|h| h.len() == 6).ok_or_else(invalid)?;
        let channel = |i: usize| {
            u8::from_str_radix(&hex[i..i + 2], 16)
                .map(|c| f32::from(c) / 255.0)
                .map_err(|_| invalid())
        };
        Ok(Rgb([channel(0)?, channel(2)?, channel(4)?]))
    }
}

/// Samples evenly spaced stops at `t` in 0..=1. Mixing happens in OKLab so the
/// steps between stops look evenly spaced in lightness and hue, which a plain
/// sRGB mix does not do (it dips through muddy, darker midpoints).
pub fn gradient(stops: &[Rgb], t: f32) -> Rgb {
    assert!(!stops.is_empty(), "a gradient needs at least one stop");
    let position = t.clamp(0.0, 1.0) * (stops.len() - 1) as f32;
    let index = (position.floor() as usize).min(stops.len().saturating_sub(2));
    let Some(next) = stops.get(index + 1) else {
        return stops[0];
    };
    let (a, b) = (to_oklab(stops[index]), to_oklab(*next));
    let f = position - index as f32;
    from_oklab([
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ])
}

fn to_oklab(Rgb(c): Rgb) -> [f32; 3] {
    let [r, g, b] = c.map(|v| {
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    });
    let l = (0.412_221_47 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

fn from_oklab([lightness, a, b]: [f32; 3]) -> Rgb {
    let l = (lightness + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m = (lightness - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s = (lightness - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let linear = [
        4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s,
        -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s,
        -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s,
    ];
    Rgb(linear.map(|v| {
        let v = v.clamp(0.0, 1.0);
        if v <= 0.003_130_8 {
            v * 12.92
        } else {
            1.055 * v.powf(1.0 / 2.4) - 0.055
        }
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gradient_hits_its_stops_exactly() {
        let stops = [Rgb([0.12, 0.2, 0.29]), Rgb([0.49, 0.61, 0.85]), Rgb([0.86, 0.84, 0.73])];
        for (t, stop) in [(0.0, stops[0]), (0.5, stops[1]), (1.0, stops[2])] {
            let got = gradient(&stops, t);
            for channel in 0..3 {
                assert!(
                    (got.0[channel] - stop.0[channel]).abs() < 1e-3,
                    "{got:?} != {stop:?} at t={t}"
                );
            }
        }
    }
}
