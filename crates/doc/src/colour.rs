//! Colour management: the shot's working space, the proof setup for soft proofing, and the
//! conversions between profiles (through `craft-cms`, a pure-Rust ICC v2/v4 colour engine).
//!
//! A drawing's RGB values mean colours in the shot's **working space** (sRGB unless the shot
//! says otherwise). The canvas converts them to the display's profile, exports carry the working
//! space's ICC profile, and imported images with an embedded profile are converted into it.
//! **Soft proofing** shows the picture as it would come out through another profile (a printing
//! press, a grey film), optionally greying the colours that profile cannot reach.
//!
//! Profiles are either built in (`srgb`, `display-p3`, `coated-fogra39`, …) or loaded from an
//! ICC file; a loaded profile's bytes travel with the shot. Every profile is checked when it is
//! chosen or read: a damaged one is refused (or, in a damaged shot, replaced by sRGB).

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

pub use craft_cms::Builtin;
use craft_cms::{ColorSpace, GamutCheck, Intent, Profile, Transform, TransformOptions};
use serde::{Deserialize, Serialize};

/// The largest ICC profile accepted (files, shots and commands).
pub const MAX_PROFILE_BYTES: usize = 4 << 20;

/// Built-in profiles offered as working spaces (RGB spaces).
pub const WORKING_SPACES: [Builtin; 6] =
    [Builtin::Srgb, Builtin::DisplayP3, Builtin::AdobeRgbCompat, Builtin::Rec2020, Builtin::ProPhotoCompat, Builtin::LinearSrgb];

/// Built-in profiles offered for soft proofing (presses, grey and RGB targets).
pub const PROOF_PROFILES: [Builtin; 6] = [Builtin::CoatedFogra39, Builtin::CoatedCmyk, Builtin::GrayGamma22, Builtin::SGray, Builtin::Srgb, Builtin::DisplayP3];

/// Built-in profiles offered for the display.
pub const DISPLAY_PROFILES: [Builtin; 4] = [Builtin::Srgb, Builtin::DisplayP3, Builtin::AdobeRgbCompat, Builtin::Rec2020];

/// Errors choosing or reading a profile.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ColourError {
    #[error("unknown built-in profile “{0}”")]
    Unknown(String),
    #[error("the profile is larger than 4 MB")]
    TooLarge,
    #[error("not a usable ICC profile: {0}")]
    Damaged(String),
    #[error("a working space must be an RGB profile")]
    NotRgb,
    #[error("the colours cannot be converted: {0}")]
    Transform(String),
}

/// One ICC profile: built in, or loaded from a file (its bytes kept with the shot).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileChoice {
    /// A built-in profile's id; empty for a loaded profile.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub id: String,
    /// A loaded profile's name (its description).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    /// A loaded profile's ICC bytes. Shots store them as a file of their own, so they are not
    /// part of the JSON.
    #[serde(skip)]
    pub icc: Option<Arc<Vec<u8>>>,
    /// Commands only: an ICC file to load (the engine reads it and clears this).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
}

impl Default for ProfileChoice {
    fn default() -> Self {
        Self::builtin(Builtin::Srgb)
    }
}

/// A profile ready for use: a built-in one is shared, a loaded one parsed once.
#[derive(Clone, Debug)]
pub enum Resolved {
    Static(&'static Profile),
    Owned(Arc<Profile>),
}

impl std::ops::Deref for Resolved {
    type Target = Profile;
    fn deref(&self) -> &Profile {
        match self {
            Resolved::Static(p) => p,
            Resolved::Owned(p) => p,
        }
    }
}

impl ProfileChoice {
    pub fn builtin(b: Builtin) -> Self {
        Self { id: b.id().to_string(), name: String::new(), icc: None, file: None }
    }

    /// A profile from ICC bytes; refused when it is too large or does not parse.
    pub fn loaded(bytes: Vec<u8>) -> Result<Self, ColourError> {
        if bytes.len() > MAX_PROFILE_BYTES {
            return Err(ColourError::TooLarge);
        }
        let p = Profile::parse(&bytes).map_err(|e| ColourError::Damaged(e.to_string()))?;
        let name: String = p.description.chars().filter(|c| !c.is_control()).take(120).collect();
        let name = if name.trim().is_empty() { "ICC profile".to_string() } else { name };
        Ok(Self { id: String::new(), name, icc: Some(Arc::new(bytes)), file: None })
    }

    /// A profile from an ICC file (capped at [`MAX_PROFILE_BYTES`]).
    pub fn from_file(path: &std::path::Path) -> Result<Self, ColourError> {
        let len = std::fs::metadata(path).map_err(|e| ColourError::Damaged(e.to_string()))?.len();
        if len > MAX_PROFILE_BYTES as u64 {
            return Err(ColourError::TooLarge);
        }
        Self::loaded(std::fs::read(path).map_err(|e| ColourError::Damaged(e.to_string()))?)
    }

    /// The built-in profile this choice names, if any.
    pub fn as_builtin(&self) -> Option<Builtin> {
        if self.icc.is_some() {
            return None;
        }
        Builtin::ALL.into_iter().find(|b| b.id() == self.id)
    }

    pub fn is_srgb(&self) -> bool {
        self.as_builtin() == Some(Builtin::Srgb)
    }

    /// The name shown to people.
    pub fn label(&self) -> String {
        match self.as_builtin() {
            Some(b) => builtin_label(b).to_string(),
            None if self.icc.is_some() => self.name.clone(),
            None => self.id.clone(),
        }
    }

    /// The profile, parsed (loaded profiles are parsed once per process and kept).
    pub fn resolve(&self) -> Result<Resolved, ColourError> {
        if let Some(icc) = &self.icc {
            type Parsed = HashMap<usize, (Arc<Vec<u8>>, Arc<Profile>)>;
            static PARSED: OnceLock<Mutex<Parsed>> = OnceLock::new();
            let key = Arc::as_ptr(icc) as usize;
            let cache = PARSED.get_or_init(Default::default);
            if let Some((_, p)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key).filter(|(b, _)| Arc::ptr_eq(b, icc)) {
                return Ok(Resolved::Owned(p.clone()));
            }
            let p = Arc::new(Profile::parse(icc).map_err(|e| ColourError::Damaged(e.to_string()))?);
            let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
            if c.len() > 32 {
                c.clear();
            }
            c.insert(key, (icc.clone(), p.clone()));
            return Ok(Resolved::Owned(p));
        }
        self.as_builtin().map(|b| Resolved::Static(b.profile())).ok_or_else(|| ColourError::Unknown(self.id.clone()))
    }

    /// The ICC bytes to embed in an exported file.
    pub fn icc_bytes(&self) -> Result<Arc<Vec<u8>>, ColourError> {
        match &self.icc {
            Some(b) => Ok(b.clone()),
            None => Ok(self.resolve()?.to_bytes()),
        }
    }

    /// Checked for use as a working space: it must resolve and be RGB.
    pub fn check_working(&self) -> Result<(), ColourError> {
        if self.resolve()?.color_space != ColorSpace::Rgb {
            return Err(ColourError::NotRgb);
        }
        Ok(())
    }

    /// Whether two choices are the same profile (a loaded copy of a built-in one counts).
    pub fn same_as(&self, other: &ProfileChoice) -> bool {
        match (self.resolve(), other.resolve()) {
            (Ok(a), Ok(b)) => a.content_hash() == b.content_hash() && a.to_bytes() == b.to_bytes(),
            _ => false,
        }
    }
}

/// A short name for a built-in profile (the library's own descriptions name other apps).
pub fn builtin_label(b: Builtin) -> &'static str {
    match b {
        Builtin::Srgb => "sRGB",
        Builtin::DisplayP3 => "Display P3",
        Builtin::AdobeRgbCompat => "Wide RGB (1998 primaries)",
        Builtin::ProPhotoCompat => "ROMM RGB",
        Builtin::LinearSrgb => "Linear sRGB",
        Builtin::AcesCg => "ACEScg",
        Builtin::Rec2020 => "Rec. 2020",
        Builtin::GrayGamma22 => "Grey, gamma 2.2",
        Builtin::SGray => "Grey, sRGB curve",
        Builtin::DotGain20Compat => "Grey, 20 % dot gain",
        Builtin::LabD50 => "Lab D50",
        Builtin::CoatedCmyk => "Coated press (CMYK)",
        Builtin::CoatedFogra39 => "Coated press FOGRA39 (CMYK)",
    }
}

/// How colours outside the target's gamut are mapped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RenderIntent {
    Perceptual,
    #[default]
    Relative,
    Saturation,
    Absolute,
}

impl RenderIntent {
    pub const ALL: [RenderIntent; 4] = [RenderIntent::Perceptual, RenderIntent::Relative, RenderIntent::Saturation, RenderIntent::Absolute];

    pub fn cms(self) -> Intent {
        match self {
            RenderIntent::Perceptual => Intent::Perceptual,
            RenderIntent::Relative => Intent::RelativeColorimetric,
            RenderIntent::Saturation => Intent::Saturation,
            RenderIntent::Absolute => Intent::AbsoluteColorimetric,
        }
    }
}

/// The shot's colour settings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ColourSettings {
    /// The space the drawings' colours are in.
    pub working: ProfileChoice,
    /// The profile soft proofing simulates.
    pub proof: ProfileChoice,
    pub intent: RenderIntent,
    /// Black point compensation (scales the darkest working colour to the proof's black).
    pub black_point: bool,
    /// Show the proof's paper white instead of the display's white (absolute rendering).
    pub paper_white: bool,
    /// While proofing, show colours the proof cannot reach in grey.
    pub gamut_warning: bool,
}

impl Default for ColourSettings {
    fn default() -> Self {
        Self {
            working: ProfileChoice::builtin(Builtin::Srgb),
            proof: ProfileChoice::builtin(Builtin::CoatedFogra39),
            intent: RenderIntent::Relative,
            black_point: true,
            paper_white: false,
            gamut_warning: false,
        }
    }
}

impl ColourSettings {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Settings read from a file: a working space that is unusable becomes sRGB, a proof profile
    /// that is unusable becomes the default press, so a damaged profile never loses the shot.
    pub fn sanitized(mut self) -> Self {
        if self.working.check_working().is_err() {
            log::warn!("the shot's working space profile is unusable; using sRGB");
            self.working = ProfileChoice::default();
        }
        if self.proof.resolve().is_err() {
            log::warn!("the shot's proof profile is unusable; using the default");
            self.proof = Self::default().proof;
        }
        self.working.file = None;
        self.proof.file = None;
        self
    }
}

/// The colour a gamut warning paints over colours the proof profile cannot reach.
pub const GAMUT_GREY: [u8; 3] = [128, 128, 128];

/// A conversion of 8- or 16-bit RGBA pixels between profiles (alpha is carried unchanged).
pub struct Converter {
    transform: Arc<Transform>,
    gamut: Option<Arc<GamutCheck>>,
}

impl std::fmt::Debug for Converter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Converter").field("gamut", &self.gamut.is_some()).finish()
    }
}

type ProofKey = (u64, u64, u64, RenderIntent, bool, bool, bool);
type ProofCache = HashMap<ProofKey, (Arc<Transform>, Option<Arc<GamutCheck>>)>;

impl Converter {
    /// From `src` to `dst` (both RGB).
    pub fn new(src: &ProfileChoice, dst: &ProfileChoice, intent: RenderIntent, black_point: bool) -> Result<Self, ColourError> {
        let (s, d) = (src.resolve()?, dst.resolve()?);
        let opts = TransformOptions { intent: intent.cms(), bpc: black_point, precise_float: false };
        let transform = craft_cms::cached(&s, &d, opts).map_err(|e| ColourError::Transform(e.to_string()))?;
        Ok(Self { transform, gamut: None })
    }

    /// The working space seen through the proof profile, shown on `display`.
    pub fn proof(settings: &ColourSettings, display: &ProfileChoice) -> Result<Self, ColourError> {
        let (w, p, d) = (settings.working.resolve()?, settings.proof.resolve()?, display.resolve()?);
        static CACHE: OnceLock<Mutex<ProofCache>> = OnceLock::new();
        let key = (w.content_hash(), p.content_hash(), d.content_hash(), settings.intent, settings.black_point, settings.paper_white, settings.gamut_warning);
        let cache = CACHE.get_or_init(Default::default);
        if let Some((t, g)) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
            return Ok(Self { transform: t.clone(), gamut: g.clone() });
        }
        let err = |e: craft_cms::CmsError| ColourError::Transform(e.to_string());
        let transform = Arc::new(Transform::proof(&w, &p, &d, settings.intent.cms(), settings.black_point, settings.paper_white).map_err(err)?);
        let gamut = if settings.gamut_warning { Some(Arc::new(GamutCheck::new(&w, &p, 2.5).map_err(err)?)) } else { None };
        let mut c = cache.lock().unwrap_or_else(|e| e.into_inner());
        if c.len() > 16 {
            c.clear();
        }
        c.insert(key, (transform.clone(), gamut.clone()));
        Ok(Self { transform, gamut })
    }

    /// Convert straight RGBA8 pixels in place. On a conversion failure the pixels are left as
    /// they were (wrong colour on screen beats a crash).
    pub fn straight_rgba(&self, px: &mut [u8]) {
        let src = px.to_vec();
        if self.transform.convert_u8(&src, 4, px, 4, true).is_err() {
            px.copy_from_slice(&src);
            return;
        }
        if let Some(g) = &self.gamut {
            let floats: Vec<[f32; 4]> = src.as_chunks::<4>().0.iter().map(|p| [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0, 1.0]).collect();
            let mut mask = vec![0u8; floats.len()];
            if g.mask_rgba(&floats, &mut mask).is_ok() {
                for (p, m) in px.as_chunks_mut::<4>().0.iter_mut().zip(mask) {
                    if m != 0 && p[3] != 0 {
                        p[..3].copy_from_slice(&GAMUT_GREY);
                    }
                }
            }
        }
    }

    /// Convert premultiplied RGBA8 pixels in place (through straight colour).
    pub fn premultiplied_rgba(&self, px: &mut [u8]) {
        let mut straight: Vec<u8> = px.as_chunks::<4>().0.iter().flat_map(|p| tooncraft_raster::unpremultiply(*p)).collect();
        self.straight_rgba(&mut straight);
        for (d, s) in px.as_chunks_mut::<4>().0.iter_mut().zip(straight.as_chunks::<4>().0) {
            *d = tooncraft_raster::premultiply(*s);
        }
    }

    /// One straight colour.
    pub fn rgb(&self, c: [u8; 3]) -> [u8; 3] {
        let mut p = [c[0], c[1], c[2], 255];
        self.straight_rgba(&mut p);
        [p[0], p[1], p[2]]
    }

    /// Convert straight RGBA16 pixels in place.
    pub fn straight_rgba16(&self, px: &mut [u16]) {
        let src = px.to_vec();
        if self.transform.convert_u16(&src, 4, px, 4, true).is_err() {
            px.copy_from_slice(&src);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_round_trip_through_json_and_labels() {
        let s = ColourSettings { working: ProfileChoice::builtin(Builtin::DisplayP3), gamut_warning: true, ..Default::default() };
        let j = serde_json::to_string(&s).unwrap();
        let back: ColourSettings = serde_json::from_str(&j).unwrap();
        assert_eq!(back, s);
        assert_eq!(back.working.label(), "Display P3");
        assert!(ColourSettings::default().is_default());
    }

    #[test]
    fn hostile_profiles_are_refused_and_damaged_shots_fall_back() {
        assert!(matches!(ProfileChoice::loaded(vec![0; 10]), Err(ColourError::Damaged(_))));
        assert_eq!(ProfileChoice::loaded(vec![0; MAX_PROFILE_BYTES + 1]), Err(ColourError::TooLarge));
        let bad = ColourSettings { working: ProfileChoice { id: "nope".into(), ..Default::default() }, ..Default::default() }.sanitized();
        assert!(bad.working.is_srgb());
        // a press profile is no working space
        assert_eq!(ProfileChoice::builtin(Builtin::CoatedFogra39).check_working(), Err(ColourError::NotRgb));
    }

    #[test]
    fn a_loaded_profile_keeps_its_bytes_and_converts_like_the_builtin() {
        let bytes = Builtin::DisplayP3.profile().to_bytes().to_vec();
        let p = ProfileChoice::loaded(bytes).unwrap();
        assert!(p.as_builtin().is_none() && p.check_working().is_ok());
        assert!(p.same_as(&ProfileChoice::builtin(Builtin::DisplayP3)));
        let a = Converter::new(&ProfileChoice::default(), &p, RenderIntent::Relative, false).unwrap();
        let b = Converter::new(&ProfileChoice::default(), &ProfileChoice::builtin(Builtin::DisplayP3), RenderIntent::Relative, false).unwrap();
        assert_eq!(a.rgb([255, 0, 0]), b.rgb([255, 0, 0]));
    }

    fn near(got: [u8; 3], want: [u8; 3]) -> bool {
        got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1)
    }

    #[test]
    fn conversions_match_the_published_values() {
        // sRGB red in Display P3 (same white, D65): (0.9175, 0.2003, 0.1386) → 8 bits
        let p3 = Converter::new(&ProfileChoice::default(), &ProfileChoice::builtin(Builtin::DisplayP3), RenderIntent::Relative, false).unwrap();
        let red = p3.rgb([255, 0, 0]);
        assert!(near(red, [234, 51, 35]), "{red:?}");
        assert!(near(p3.rgb([255, 255, 255]), [255, 255, 255]));
        // the sRGB curve: 128/255 is 0.2158 in linear light (55 of 255), and back again
        let lin = ProfileChoice::builtin(Builtin::LinearSrgb);
        let to_linear = Converter::new(&ProfileChoice::default(), &lin, RenderIntent::Relative, false).unwrap();
        let grey = to_linear.rgb([128, 128, 128]);
        assert!(near(grey, [55, 55, 55]), "{grey:?}");
        assert!(near(to_linear.rgb([255, 0, 0]), [255, 0, 0]), "same primaries");
        let back = Converter::new(&lin, &ProfileChoice::default(), RenderIntent::Relative, false).unwrap();
        assert!(near(back.rgb([55, 55, 55]), [128, 128, 128]));
        assert!(near(back.rgb([0, 0, 0]), [0, 0, 0]));
    }

    #[test]
    fn soft_proof_dulls_saturated_colours_and_the_gamut_warning_greys_them() {
        let mut s = ColourSettings::default();
        let display = ProfileChoice::default();
        let proof = Converter::proof(&s, &display).unwrap();
        let blue = proof.rgb([0, 0, 255]);
        assert_ne!(blue, [0, 0, 255], "a press cannot print sRGB blue");
        s.gamut_warning = true;
        let warn = Converter::proof(&s, &display).unwrap();
        assert_eq!(warn.rgb([0, 0, 255]), GAMUT_GREY);
        // a mid grey is in gamut
        assert_ne!(warn.rgb([128, 120, 110]), GAMUT_GREY);
        // alpha is carried and transparent pixels are left alone
        let mut px = [0, 0, 255, 0, 0, 0, 255, 128];
        warn.straight_rgba(&mut px);
        assert_eq!((px[3], px[7]), (0, 128));
    }
}
