//! An effect's numeric parameters by name, for the graph editor: read from and written through
//! the effect's own serde form, so every effect kind (and any kind added later) takes part
//! without a list to keep in step. Only real numbers count (radius, amount, angle and so on);
//! switches, whole-number settings (seeds, counts, layer ids), colours and point lists are left
//! alone. Every written value goes back through [`EffectKind::sanitized`].

use tooncraft_fx::{EffectKind, MAX_KEYS};

use crate::{EngineError, Result};

/// The real-number parameters of `k`, as (name, value), in name order.
pub fn params(k: &EffectKind) -> Vec<(String, f32)> {
    let Ok(serde_json::Value::Object(map)) = serde_json::to_value(k) else { return Vec::new() };
    map.into_iter()
        .filter_map(|(name, v)| match v {
            serde_json::Value::Number(n) if n.is_f64() => n.as_f64().map(|f| (name, f as f32)),
            _ => None,
        })
        .filter(|(_, v)| v.is_finite())
        .collect()
}

/// `k` with the parameter `name` set to `value` (then sanitized), or `None` when it has no such
/// real-number parameter.
pub fn with_param(k: &EffectKind, name: &str, value: f32) -> Option<EffectKind> {
    if !value.is_finite() {
        return None;
    }
    let serde_json::Value::Object(mut map) = serde_json::to_value(k).ok()? else { return None };
    match map.get(name) {
        Some(serde_json::Value::Number(n)) if n.is_f64() => {}
        _ => return None,
    }
    map.insert(name.to_owned(), serde_json::Number::from_f64(value as f64)?.into());
    let out: EffectKind = serde_json::from_value(serde_json::Value::Object(map)).ok()?;
    Some(out.sanitized())
}

/// The value of parameter `name` of `k`.
pub fn param(k: &EffectKind, name: &str) -> Option<f32> {
    params(k).into_iter().find(|(n, _)| n == name).map(|(_, v)| v)
}

/// Move the keys at `frames` of effect `fx` by `by_frames`, adding `by_value` to parameter `name`
/// when one is given. Refused whole, like peg keys: a missing key, a key landing before frame 0,
/// past `last` or on a key that stays.
pub(crate) fn move_keys(fx: &mut tooncraft_fx::Effect, frames: &[u32], by_frames: i64, name: Option<&str>, by_value: f32, last: u32) -> Result<()> {
    let by_value = if by_value.is_finite() { by_value } else { 0.0 };
    let mut failed = false;
    let mut keys = fx.keys.clone();
    tooncraft_doc::keyed::move_keys(
        &mut keys,
        |k| k.frame,
        frames,
        by_frames,
        last,
        MAX_KEYS,
        |k, to| {
            let value = match name {
                Some(n) if by_value != 0.0 => match param(&k.value, n).and_then(|v| with_param(&k.value, n, v + by_value)) {
                    Some(v) => v,
                    None => {
                        failed = true;
                        k.value.clone()
                    }
                },
                _ => k.value.clone(),
            };
            tooncraft_fx::EffectKey { frame: to, value }
        },
    )?;
    if failed {
        return Err(EngineError::EffectMismatch);
    }
    fx.keys = keys;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn real_parameters_are_listed_and_set_and_the_rest_left_alone() {
        let k = EffectKind::Glow { radius: 4.0, intensity: 0.5, colour: [255, 0, 0] };
        let p = params(&k);
        assert_eq!(p, [("intensity".to_owned(), 0.5), ("radius".to_owned(), 4.0)]);
        let k2 = with_param(&k, "radius", 9.0).unwrap();
        assert_eq!(param(&k2, "radius"), Some(9.0));
        assert_eq!(param(&k2, "intensity"), Some(0.5));
        assert!(with_param(&k, "colour", 1.0).is_none(), "not a number");
        assert!(with_param(&k, "type", 1.0).is_none());
        assert!(with_param(&k, "nope", 1.0).is_none());
        assert!(with_param(&k, "radius", f32::NAN).is_none());
        // set values go through the effect's own limits
        let huge = with_param(&k, "radius", 1e30).unwrap();
        assert_eq!(huge, huge.clone().sanitized());
        assert!(param(&huge, "radius").is_some_and(|r| r < 1e30));
    }

    #[test]
    fn whole_number_settings_are_not_parameters() {
        let k = EffectKind::Trails { count: 3, step: 2, fade: 0.5 };
        assert_eq!(params(&k), [("fade".to_owned(), 0.5)]);
    }
}
