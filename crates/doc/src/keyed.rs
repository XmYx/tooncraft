//! Moving the keys of a keyed value (camera keys, opacity keys) in time and value as one change,
//! the way the graph editor drags them. Peg keys have their own copy in [`crate::peg::Peg::move_keys`]
//! because they also carry eases.

use std::collections::BTreeSet;

use crate::DocError;

const MAX_FRAMES_I64: i64 = crate::MAX_FRAMES as i64;

/// Move the keys at `frames` by `by_frames`; `shift` makes a moved key from the old one and its new
/// frame (and changes its value). Nothing changes when a key is missing, would land before frame 0
/// or past `last`, or on a key that is not moving. At most `cap` frames are looked at. Returns
/// the moved keys' new frames.
pub fn move_keys<K>(
    keys: &mut Vec<K>,
    frame_of: impl Fn(&K) -> u32,
    frames: &[u32],
    by_frames: i64,
    last: u32,
    cap: usize,
    mut shift: impl FnMut(&K, u32) -> K,
) -> Result<Vec<u32>, DocError> {
    let moving: BTreeSet<u32> = frames.iter().copied().take(cap).collect();
    if moving.is_empty() {
        return Err(DocError::NoKeysChosen);
    }
    let present: BTreeSet<u32> = keys.iter().map(&frame_of).collect();
    if let Some(f) = moving.iter().find(|f| !present.contains(f)) {
        return Err(DocError::NoKey(*f));
    }
    let mut out = Vec::with_capacity(keys.len());
    let mut moved = Vec::with_capacity(moving.len());
    for k in keys.iter() {
        let f = frame_of(k);
        if !moving.contains(&f) {
            continue;
        }
        let to = f as i64 + by_frames.clamp(-MAX_FRAMES_I64, MAX_FRAMES_I64);
        if to < 0 {
            return Err(DocError::KeyBeforeStart);
        }
        let to = u32::try_from(to).map_err(|_| DocError::NoFrame(u32::MAX))?;
        if to > last {
            return Err(DocError::NoFrame(to));
        }
        if present.contains(&to) && !moving.contains(&to) {
            return Err(DocError::KeyInTheWay(to));
        }
        out.push(shift(k, to));
        moved.push(to);
    }
    let staying = std::mem::take(keys).into_iter().filter(|k| !moving.contains(&frame_of(k)));
    out.extend(staying);
    out.sort_by_key(|k| frame_of(k));
    *keys = out;
    Ok(moved)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(keys: &mut Vec<(u32, f32)>, frames: &[u32], by: i64, last: u32) -> Result<Vec<u32>, DocError> {
        move_keys(keys, |k| k.0, frames, by, last, 100, |k, to| (to, k.1 + 1.0))
    }

    #[test]
    fn keys_move_together_and_refusals_change_nothing() {
        let mut keys = vec![(0, 0.0), (5, 5.0), (9, 9.0)];
        assert_eq!(run(&mut keys, &[5, 9], 2, 20), Ok(vec![7, 11]));
        assert_eq!(keys, [(0, 0.0), (7, 6.0), (11, 10.0)]);
        let before = keys.clone();
        assert_eq!(run(&mut keys, &[7], -7, 20), Err(DocError::KeyInTheWay(0)));
        assert_eq!(run(&mut keys, &[0], -1, 20), Err(DocError::KeyBeforeStart));
        assert_eq!(run(&mut keys, &[11], 10, 20), Err(DocError::NoFrame(21)));
        assert_eq!(run(&mut keys, &[3], 1, 20), Err(DocError::NoKey(3)));
        assert_eq!(keys, before, "refusals change nothing");
        // every key moving together never collides with itself
        assert_eq!(run(&mut keys, &[0, 7, 11], 1, 20), Ok(vec![1, 8, 12]));
        assert_eq!(run(&mut keys, &[1], i64::MIN, 20), Err(DocError::KeyBeforeStart));
        assert_eq!(run(&mut keys, &[], 1, 20), Err(DocError::NoKeysChosen), "an empty move is refused, not an empty undo step");
    }
}
