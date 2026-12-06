//! Font database construction and fallback behavior.

use cosmic_text::fontdb::{self, FaceInfo};
use cosmic_text::skrifa::{FontRef, MetadataProvider, Tag};
use cosmic_text::{Attrs, CacheKeyFlags, Fallback, Family, FontSystem};
use unicode_script::Script;

/// The face used for the printer's primary font and for the baseline sample.
#[derive(Clone, Debug)]
pub(super) struct FaceRef {
    /// Family name of the face, as fontdb reports it.
    pub family: String,
    /// Face style.
    pub style: fontdb::Style,
    /// Face stretch.
    pub stretch: fontdb::Stretch,
}

/// Text attributes for the primary face.
///
/// The family is passed in so callers can hold a local clone. An `Attrs` value
/// that borrowed the painter would clash with the mutable borrow of the font
/// system used for shaping. The weight is the one the caller asks for, so a
/// bold run resolves to the bold face instead of the primary face's weight.
pub(super) fn face_attrs<'a>(family: &'a str, face: &FaceRef, weight: fontdb::Weight) -> Attrs<'a> {
    Attrs::new()
        .family(Family::Name(family))
        .weight(weight)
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

/// The fontdb IDs of the bundled faces.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct BundledFaces {
    /// The bundled face for regular text.
    pub regular: Option<fontdb::ID>,
    /// The bundled face for bold text.
    pub bold: Option<fontdb::ID>,
}

/// Builds a font database with the bundled faces, then runs `load`.
///
/// `load` adds the faces a caller wants after the bundled ones, such as the
/// system fonts or extra face data. Faces of the bundled family that `load`
/// adds are dropped afterwards, so a copy of IBM Plex Mono cannot shadow the
/// bundled weight set. The returned IDs name the bundled faces for that filter.
pub(super) fn bundled_db_with(
    load: impl FnOnce(&mut fontdb::Database),
) -> (fontdb::Database, BundledFaces) {
    let mut db = fontdb::Database::new();
    #[cfg(feature = "bundled-font")]
    let bundled = BundledFaces {
        regular: load_bundled(
            &mut db,
            include_bytes!("../../fonts/IBMPlexMono-Medium.ttf"),
        ),
        bold: load_bundled(&mut db, include_bytes!("../../fonts/IBMPlexMono-Bold.ttf")),
    };
    #[cfg(not(feature = "bundled-font"))]
    let bundled = BundledFaces::default();
    load(&mut db);
    let family = bundled
        .regular
        .and_then(|id| db.face(id))
        .and_then(|face| face.families.first())
        .map(|(name, _)| name.clone());
    if let Some(family) = family {
        drop_shadowing_faces(&mut db, &bundled, &family);
    }
    (db, bundled)
}

/// Loads one bundled face without copying its bytes.
#[cfg(feature = "bundled-font")]
fn load_bundled(db: &mut fontdb::Database, data: &'static [u8]) -> Option<fontdb::ID> {
    use cosmic_text::fontdb::Source;

    db.load_font_source(Source::Binary(std::sync::Arc::new(data)))
        .first()
        .copied()
}

/// Removes every face of `family` that is not one of the bundled faces.
///
/// A system font of the same family would otherwise win a weight query for its
/// exact weight and shadow the bundled faces.
pub(super) fn drop_shadowing_faces(
    db: &mut fontdb::Database,
    bundled: &BundledFaces,
    family: &str,
) {
    let kept = [bundled.regular, bundled.bold];
    let shadowed: Vec<fontdb::ID> = db
        .faces()
        .filter(|face| !kept.contains(&Some(face.id)))
        .filter(|face| {
            face.families
                .iter()
                .any(|(name, _)| name.eq_ignore_ascii_case(family))
        })
        .map(|face| face.id)
        .collect();
    for id in shadowed {
        db.remove_face(id);
    }
}

/// Whether a face draws text at `requested` without a synthetic strike.
///
/// A face whose static weight is at least the requested weight draws it
/// directly. A variable face whose `wght` axis covers the requested weight can
/// be instantiated at it. Every other face needs the fallback strike.
pub(super) fn face_can_reach_weight(
    static_weight: fontdb::Weight,
    axis: Option<(f32, f32)>,
    requested: fontdb::Weight,
) -> bool {
    if static_weight.0 >= requested.0 {
        return true;
    }
    let requested = f32::from(requested.0);
    axis.is_some_and(|(min, max)| min <= requested && requested <= max)
}

/// The `wght` axis range of a face, when the font varies its weight.
pub(super) fn wght_axis(db: &fontdb::Database, id: fontdb::ID) -> Option<(f32, f32)> {
    db.with_face_data(id, |data, index| {
        let font = FontRef::from_index(data, index).ok()?;
        let axis = font.axes().get_by_tag(Tag::new(b"wght"))?;
        Some((axis.min_value(), axis.max_value()))
    })
    .flatten()
}

/// Builds a font database with the bundled faces first and system faces last.
pub(super) fn bundled_db(with_system: bool) -> fontdb::Database {
    bundled_db_with(|db| {
        if with_system {
            db.load_system_fonts();
        }
    })
    .0
}

/// Builds a font system over `db` with the empty fallback rules.
pub(super) fn fonts_from(db: fontdb::Database) -> FontSystem {
    FontSystem::new_with_locale_and_db_and_fallback(String::from("en-US"), db, EmptyFallback)
}

/// Picks the face that draws the printer's primary font.
///
/// IBM Plex Mono wins when present so a system copy cannot shadow the bundled
/// faces. Otherwise the first monospaced face is used, then the first face.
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
        style: face.style,
        stretch: face.stretch,
    })
}

#[cfg(test)]
mod tests {
    use cosmic_text::fontdb::Weight;

    use super::face_can_reach_weight;

    #[test]
    fn the_real_bold_decision_reads_face_attributes() {
        let requested = Weight::BOLD;
        let cases = [
            (Weight::NORMAL, None, false),
            (Weight::NORMAL, Some((400.0, 900.0)), true),
            (Weight::NORMAL, Some((400.0, 600.0)), false),
            (Weight::BOLD, None, true),
            (Weight::SEMIBOLD, None, false),
            (Weight::NORMAL, Some((100.0, 700.0)), true),
            (Weight::NORMAL, Some((701.0, 900.0)), false),
        ];
        for (static_weight, axis, expected) in cases {
            assert_eq!(
                face_can_reach_weight(static_weight, axis, requested),
                expected,
                "static {static_weight:?}, axis {axis:?}"
            );
        }
    }
}
