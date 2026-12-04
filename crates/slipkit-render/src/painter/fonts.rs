//! Font database construction and fallback behavior.

use cosmic_text::fontdb::{self, FaceInfo};
use cosmic_text::{Attrs, CacheKeyFlags, Fallback, Family, FontSystem};
use unicode_script::Script;

/// The face used for the printer's primary font and for the baseline sample.
#[derive(Clone, Debug)]
pub(super) struct FaceRef {
    /// Family name of the face, as fontdb reports it.
    pub family: String,
    /// Face weight.
    pub weight: fontdb::Weight,
    /// Face style.
    pub style: fontdb::Style,
    /// Face stretch.
    pub stretch: fontdb::Stretch,
}

/// Text attributes for the primary face.
///
/// The family is passed in so callers can hold a local clone. An `Attrs` value
/// that borrowed the painter would clash with the mutable borrow of the font
/// system used for shaping.
pub(super) fn face_attrs<'a>(family: &'a str, face: &FaceRef) -> Attrs<'a> {
    Attrs::new()
        .family(Family::Name(family))
        .weight(face.weight)
        .style(face.style)
        .stretch(face.stretch)
        .cache_key_flags(CacheKeyFlags::empty())
}

/// Fallback rules that never name a family.
///
/// cosmic-text then tries every face in the database after the primary one, in
/// load order. That keeps fallback deterministic and independent of the
/// platform's font list.
pub(super) struct EmptyFallback;

impl Fallback for EmptyFallback {
    fn common_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn forbidden_fallback(&self) -> &[&'static str] {
        &[]
    }

    fn script_fallback(&self, _script: Script, _locale: &str) -> &[&'static str] {
        &[]
    }
}

/// Builds a font database with the bundled face first and system faces last.
pub(super) fn bundled_db(with_system: bool) -> fontdb::Database {
    let mut db = fontdb::Database::new();
    #[cfg(feature = "bundled-font")]
    db.load_font_data(include_bytes!("../../fonts/IBMPlexMono-Regular.ttf").to_vec());
    if with_system {
        db.load_system_fonts();
    }
    db
}

/// Builds a font system over `db` with the empty fallback rules.
pub(super) fn fonts_from(db: fontdb::Database) -> FontSystem {
    FontSystem::new_with_locale_and_db_and_fallback(String::from("en-US"), db, EmptyFallback)
}

/// Picks the face that draws the printer's primary font.
///
/// IBM Plex Mono wins when present so a system copy cannot shadow the bundled
/// face. Otherwise the first monospaced face is used, then the first face.
pub(super) fn select_primary(db: &fontdb::Database) -> Option<FaceRef> {
    let faces: Vec<&FaceInfo> = db.faces().collect();
    let plex = faces.iter().find(|face| {
        face.families
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case("IBM Plex Mono"))
    });
    let monospaced = faces.iter().find(|face| face.monospaced);
    let face = plex.or(monospaced).or_else(|| faces.first())?;
    let family = face.families.first()?.0.clone();
    Some(FaceRef {
        family,
        weight: face.weight,
        style: face.style,
        stretch: face.stretch,
    })
}
