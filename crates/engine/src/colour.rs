//! Colour management commands: the working space (assigned, or converted with every drawing,
//! swatch, vector line and the paper) and the soft-proof setup. See `tooncraft_doc::colour`.

use tooncraft_doc::colour::{ColourError, Converter, ProfileChoice, RenderIntent};

use crate::undo::{Entry, Part};
use crate::{Engine, EngineError, Result};

/// A profile from a command: a file named in it is read (and checked) now.
fn load(mut p: ProfileChoice) -> Result<ProfileChoice> {
    if let Some(file) = p.file.take() {
        return Ok(ProfileChoice::from_file(std::path::Path::new(&file))?);
    }
    if p.icc.is_none() {
        p.name.clear();
    }
    p.resolve()?;
    Ok(p)
}

/// Make `profile` the shot's working space (one undo step). With `convert`, the colours are
/// converted so they look the same in the new space; without, the numbers stay and are read in
/// the new space ("assign").
pub(crate) fn set_working_space(e: &mut Engine, profile: ProfileChoice, convert: bool) -> Result<()> {
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    let profile = load(profile)?;
    profile.check_working()?;
    if profile == e.project.colour.working {
        return Ok(());
    }
    let before = Box::new(e.project.clone());
    if convert && !profile.same_as(&e.project.colour.working) {
        let c = Converter::new(&e.project.colour.working, &profile, RenderIntent::Relative, true)?;
        convert_all(e, &c);
    }
    e.project.colour.working = profile;
    e.push(Entry { label: if convert { "Convert to profile".into() } else { "Assign profile".into() }, parts: vec![Part::Whole(before)] });
    Ok(())
}

/// Every colour of the shot through `c`: drawings, vector lines, swatches and the paper.
fn convert_all(e: &mut Engine, c: &Converter) {
    let ids: Vec<_> = e.project.drawing_ids().collect();
    for id in ids {
        let Some(s) = e.project.drawing_mut(id) else { continue };
        let indices: Vec<u32> = s.tiles().map(|(i, _)| i).collect();
        for i in indices {
            if let Some(t) = s.tile_mut(i) {
                c.premultiplied_rgba(t.bytes_mut());
            }
        }
    }
    let rgba = |c: &Converter, p: [u8; 4]| {
        let [r, g, b] = c.rgb([p[0], p[1], p[2]]);
        [r, g, b, p[3]]
    };
    for v in e.project.vectors.values_mut() {
        for s in v.strokes.iter_mut() {
            s.color = rgba(c, s.color);
        }
    }
    for p in e.project.palettes.iter_mut() {
        for s in p.swatches.iter_mut() {
            s.rgb = c.rgb(s.rgb);
            for stop in s.gradient.iter_mut() {
                stop.rgba = rgba(c, stop.rgba);
            }
        }
    }
    e.project.paper.color = c.rgb(e.project.paper.color);
}

/// 16 or 8 bits per channel for the shot's drawings (one undo step).
pub(crate) fn set_bit_depth(e: &mut Engine, deep: bool) -> Result<()> {
    if e.is_stroking() {
        return Err(EngineError::Busy);
    }
    if e.project.is_deep() == deep {
        return Ok(());
    }
    let before = Box::new(e.project.clone());
    e.project.set_deep(deep);
    e.push(Entry { label: if deep { "16-bit drawings".into() } else { "8-bit drawings".into() }, parts: vec![Part::Whole(before)] });
    Ok(())
}

/// The soft-proof setup (a view setting stored with the shot, not an undo step).
pub(crate) fn set_proof(e: &mut Engine, proof: ProfileChoice, intent: RenderIntent, black_point: bool, paper_white: bool, gamut_warning: bool) -> Result<()> {
    let proof = load(proof)?;
    let c = &mut e.project.colour;
    c.proof = proof;
    c.intent = intent;
    c.black_point = black_point;
    c.paper_white = paper_white;
    c.gamut_warning = gamut_warning;
    e.touch();
    Ok(())
}

impl From<ColourError> for EngineError {
    fn from(e: ColourError) -> Self {
        EngineError::Colour(e.to_string())
    }
}
