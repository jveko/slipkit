//! Development tasks. Run with `cargo xtask <task>`.
//!
//! - `profiles [--input FILE]`: regenerate `escpos.json` from escpos-printer-db
//! - `schema`: regenerate the document JSON Schema
//! - `flutter-fixtures`: regenerate the Dart package's fixture documents

use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use serde_json::{Map, Value, json};
use slipkit::ui::{
    self, BarcodeKind, CutMode, Dither, Ecc, Hri, Justify, Length, Receipt, TextAlign,
};
use slipkit::{Encoder, RenderMode, profile};

/// escpos-printer-db commit the bundled profiles are generated from.
const ESCPOS_DB_COMMIT: &str = "e5bd45da2ae535d3874f9da94f355b4db4733344";
const ESCPOS_DB_REPO: &str = "receipt-print-hq/escpos-printer-db";

/// A 4 by 4 grayscale PNG, 75 bytes, as standard padded base64.
const FIXTURE_IMAGE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAQAAAAECAAAAACMmsGiAAAAEklEQVR42mNgYPj/nwFMwGgGAE/EB/kuFZD6AAAAAElFTkSuQmCC";

/// Upstream column counts for these models are wrong. Keep the default cell widths.
const CELL_WIDTH_EXCEPTIONS: [&str; 2] = ["NT-80-V-UL", "TSP800"];

/// Models with a partial cutter only. Upstream lists a full cut for them.
const PARTIAL_ONLY: [&str; 3] = ["TM-T88II", "TM-T88III", "ITPP047"];

/// Models whose cut command feeds the paper to the cutter (ESC/POS `GS V`
/// function B), from a model-specific command reference.
const FUNCTION_B: [&str; 29] = [
    "TM-L90",
    "TM-P80",
    "TM-P80-42col",
    "TM-T20II",
    "TM-T20II-42col",
    "TM-T20III",
    "TM-T70",
    "TM-T70-SA",
    "TM-T70II",
    "TM-T70II-CH",
    "TM-T70II-CH-58mm",
    "TM-T70II-SA",
    "TM-T88II",
    "TM-T88III",
    "TM-T88IV",
    "TM-T88IV-SA",
    "TM-T88V",
    "TM-U220B",
    "TM-m30III",
    "CT-S651",
    "TSP600",
    "TSP800",
    "TUP500",
    "RP-F10-58mm",
    "RP-F10-80mm",
    "T-1",
    "TH230",
    "TH230Plus",
    "ITPP047",
];

/// Model names that resolve to another bundled profile.
///
/// Epson TM-T88VI Technical Reference Guide Rev. M and TM-T88VII Technical
/// Reference Guide Rev. F, "Replacement of the TM-T88V > Compatibility" both
/// state that printing and character specifications match the TM-T88V.
///
/// Epson TM-m30II Technical Reference Guide Rev. G lists 203 dpi, 576
/// printable dots at 80 mm, 48/57/64 columns and ESC/POS, which match the
/// bundled TM-m30III profile.
const ALIASES: [(&str, &[&str]); 2] = [
    ("TM-T88V", &["TM-T88VI", "TM-T88VII"]),
    ("TM-m30III", &["TM-m30II"]),
];

type Result<T> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("profiles") => profiles(&args[1..]),
        Some("schema") => schema(),
        Some("flutter-fixtures") => flutter_fixtures(),
        _ => {
            eprintln!("usage: cargo xtask <profiles [--input FILE] | schema | flutter-fixtures>");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn core_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("crates")
        .join("slipkit-core")
}

/// Converts escpos-printer-db's `dist/capabilities.json` into slipkit's
/// profile format.
fn profiles(args: &[String]) -> Result<()> {
    let raw = match args {
        [flag, path] if flag == "--input" => std::fs::read_to_string(path)?,
        [] => download_capabilities()?,
        _ => return Err("usage: cargo xtask profiles [--input FILE]".into()),
    };
    let database: Value = serde_json::from_str(&raw)?;
    let source_profiles = database["profiles"]
        .as_object()
        .ok_or("capabilities.json has no `profiles` object")?;

    let mut profiles = Vec::with_capacity(source_profiles.len());
    for (id, source) in source_profiles {
        profiles.push(convert_profile(id, source).map_err(|e| format!("profile {id}: {e}"))?);
    }

    let output = json!({
        "source": format!("{ESCPOS_DB_REPO}@{ESCPOS_DB_COMMIT} (CC-BY-4.0)"),
        "profiles": profiles,
    });
    let path = core_dir().join("data/profiles/escpos.json");
    write_json(&path, &output)?;

    // Fails here, not at runtime, if the conversion drifts from the Rust types.
    let check: Vec<slipkit_core::Profile> = serde_json::from_value(output["profiles"].clone())?;
    println!("wrote {} profiles to {}", check.len(), path.display());
    Ok(())
}

fn download_capabilities() -> Result<String> {
    let url = format!(
        "https://raw.githubusercontent.com/{ESCPOS_DB_REPO}/{ESCPOS_DB_COMMIT}/dist/capabilities.json"
    );
    let output = Command::new("curl").args(["-fsSL", &url]).output()?;
    if !output.status.success() {
        return Err(format!(
            "curl failed for {url}: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(output.stdout)?)
}

fn convert_profile(id: &str, source: &Value) -> Result<Value> {
    let text =
        |key: &str| -> String { source[key].as_str().unwrap_or_default().trim().to_string() };
    let feature = |key: &str| -> Result<bool> {
        source["features"][key]
            .as_bool()
            .ok_or_else(|| format!("missing feature flag `{key}`").into())
    };

    let paper_width_dots = source["media"]["width"]["pixels"].as_u64();
    let mut fonts: Vec<Value> = object(&source["fonts"])?
        .iter()
        .map(|(index, font)| -> Result<Value> {
            let index = index.parse::<u8>()?;
            let columns = font["columns"].as_u64().ok_or("font without columns")?;
            let mut converted = json!({
                "index": index,
                "name": font["name"].as_str().unwrap_or_default(),
                "columns": columns,
            });
            if !CELL_WIDTH_EXCEPTIONS.contains(&id)
                && let (Some(paper_width_dots), Some(default)) =
                    (paper_width_dots, default_cell_width(index))
                && columns != 0
            {
                let cell_width = paper_width_dots / columns;
                if cell_width != 0 && cell_width != default {
                    converted["cell_width"] = json!(cell_width);
                }
            }
            Ok(converted)
        })
        .collect::<Result<_>>()?;
    fonts.sort_by_key(|font| font["index"].as_u64());

    let mut code_pages: Vec<Value> = object(&source["codePages"])?
        .iter()
        .filter(|(_, name)| name.as_str() != Some("Unknown"))
        .map(|(slot, name)| -> Result<Value> {
            Ok(json!({ "slot": slot.parse::<u8>()?, "name": name }))
        })
        .collect::<Result<_>>()?;
    code_pages.sort_by_key(|page| page["slot"].as_u64());

    let media = &source["media"];
    let mut converted_media = Map::new();
    converted_media.insert("kind".into(), json!("roll"));
    if let Some(dpi) = media["dpi"].as_u64() {
        converted_media.insert("dpi".into(), json!(dpi));
    }
    if let Some(mm) = media["width"]["mm"].as_f64() {
        converted_media.insert("width_mm".into(), json!(mm));
    }
    if let Some(dots) = media["width"]["pixels"].as_u64() {
        converted_media.insert("width_dots".into(), json!(dots));
    }

    let mut profile = json!({
        "id": id,
        "name": text("name"),
        "vendor": text("vendor"),
        "protocol": "escpos",
        "media": converted_media,
        "fonts": fonts,
        "code_pages": code_pages,
        "caps": {
            "barcode_a": feature("barcodeA")?,
            "barcode_b": feature("barcodeB")?,
            "bit_image_column": feature("bitImageColumn")?,
            "bit_image_raster": feature("bitImageRaster")?,
            "graphics": feature("graphics")?,
            "high_density": feature("highDensity")?,
            "qr": feature("qrCode")?,
            "pdf417": feature("pdf417Code")?,
            "cut_full": feature("paperFullCut")?,
            "cut_partial": feature("paperPartCut")?,
            "pulse_standard": feature("pulseStandard")?,
            "pulse_bel": feature("pulseBel")?,
            "star_commands": feature("starCommands")?,
        },
    });
    if PARTIAL_ONLY.contains(&id) {
        profile["caps"]["cut_full"] = json!(false);
    }
    if FUNCTION_B.contains(&id) {
        profile["caps"]["cut_feeds_to_cutter"] = json!(true);
    }
    let notes = text("notes");
    if !notes.is_empty() {
        profile["notes"] = json!(notes);
    }
    if let Some((_, aliases)) = ALIASES.iter().find(|(profile_id, _)| *profile_id == id) {
        profile["aliases"] = json!(aliases);
    }
    Ok(profile)
}

fn object(value: &Value) -> Result<&Map<String, Value>> {
    value.as_object().ok_or_else(|| "expected an object".into())
}

/// Default cell width in dots for a font index, if the font has a default.
fn default_cell_width(index: u8) -> Option<u64> {
    match index {
        0 => Some(12),
        1 => Some(9),
        _ => None,
    }
}

/// Writes the document JSON Schema next to the core crate.
fn schema() -> Result<()> {
    let path = core_dir().join("schema/document.schema.json");
    let schema = schemars::schema_for!(slipkit_core::Document);
    write_json(&path, &schema)?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Writes indented JSON with a trailing newline. The schema test in
/// slipkit-core serializes the same way, so the two must stay in sync.
fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<()> {
    let mut text = serde_json::to_string_pretty(value)?;
    text.push('\n');
    std::fs::write(path, text)?;
    Ok(())
}

/// Writes bytes and prints the path.
fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    std::fs::write(path, bytes)?;
    println!("wrote {}", path.display());
    Ok(())
}

fn flutter_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("bindings")
        .join("flutter")
}

/// The receipt every fixture and encode test compares against.
fn kitchen_sink() -> Receipt {
    Receipt::new()
        .child(
            ui::text("KOPI SENJA")
                .size(2, 2)
                .bold()
                .align(TextAlign::Center),
        )
        .child(ui::divider().fill('='))
        .child(
            ui::row()
                .justify(Justify::SpaceBetween)
                .child(ui::text("Café latte").width(Length::Percent(70)))
                .child(
                    ui::text("56.000")
                        .width(Length::Chars(12))
                        .align(TextAlign::Right),
                ),
        )
        .child(
            ui::row()
                .justify(Justify::SpaceBetween)
                .bold()
                .child(ui::text("TOTAL"))
                .child(ui::spacer())
                .child(ui::text("56.000")),
        )
        .child(
            ui::image_base64(FIXTURE_IMAGE)
                .target_width(256)
                .dither(Dither::FloydSteinberg),
        )
        .child(ui::qr("https://example.com/r/123").module(6).ecc(Ecc::M))
        .child(
            ui::barcode(BarcodeKind::Code128, "ABC-123")
                .height(80)
                .hri(Hri::Below),
        )
        .child(ui::feed(2))
        .child(ui::cut().mode(CutMode::Partial))
        .child(ui::drawer().pin(2))
}

/// The receipt whose encode report carries the substitution entries.
fn substitutions() -> Receipt {
    Receipt::new()
        .child(ui::text("SUBSTITUTIONS"))
        .child(ui::barcode(BarcodeKind::Code128, "ABC-1234567890-XYZW").height(40))
        .child(ui::cut().mode(CutMode::Full))
        .child(ui::drawer().pin(2))
}

/// Writes the receipt documents the Dart package's tests compare against.
///
/// The folder is emptied first, so a fixture the generator stops writing
/// shows up as a deletion in `git status` instead of staying behind.
fn flutter_fixtures() -> Result<()> {
    let dir = flutter_dir().join("test").join("fixtures");
    if dir.exists() {
        std::fs::remove_dir_all(&dir)?;
    }
    std::fs::create_dir_all(&dir)?;
    for (name, receipt) in [
        ("receipt", kitchen_sink()),
        ("substitutions", substitutions()),
    ] {
        write_document(&dir.join(format!("{name}.json")), receipt.document())?;
    }

    let tm_t88v = profile::find("TM-T88V")?;
    let tsp100iv = profile::find("TSP100IV")?;
    let generic = profile::find("generic-80mm")?;
    for (slug, printer) in [
        ("tm-t88v", &tm_t88v),
        ("tsp100iv", &tsp100iv),
        ("generic-80mm", &generic),
    ] {
        let receipt = kitchen_sink();
        let document = receipt.document();
        let output = Encoder::new(printer).encode(document)?;
        write_bytes(&dir.join(format!("receipt.{slug}.bin")), &output.bytes)?;
        write_json(
            &dir.join(format!("receipt.{slug}.report.json")),
            &serde_json::to_value(&output.report)?,
        )?;
        let png = Encoder::new(printer).preview(document)?;
        write_bytes(&dir.join(format!("receipt.{slug}.png")), &png)?;
    }

    let receipt = kitchen_sink();
    let output = Encoder::new(&generic)
        .mode(RenderMode::Raster)
        .encode(receipt.document())?;
    write_bytes(&dir.join("receipt.generic-80mm.raster.bin"), &output.bytes)?;
    write_json(
        &dir.join("receipt.generic-80mm.raster.report.json"),
        &serde_json::to_value(&output.report)?,
    )?;
    let png = Encoder::new(&tsp100iv)
        .mode(RenderMode::Raster)
        .preview(receipt.document())?;
    write_bytes(&dir.join("receipt.tsp100iv.raster.png"), &png)?;

    let receipt = substitutions();
    let output = Encoder::new(&generic).encode(receipt.document())?;
    write_bytes(&dir.join("substitutions.generic-80mm.bin"), &output.bytes)?;
    write_json(
        &dir.join("substitutions.generic-80mm.report.json"),
        &serde_json::to_value(&output.report)?,
    )?;
    Ok(())
}

/// Writes a document in the model's key order, with a trailing newline.
fn write_document(path: &Path, document: &slipkit::Document) -> Result<()> {
    let mut text = serde_json::to_string_pretty(document)?;
    text.push('\n');
    std::fs::write(path, text)?;
    println!("wrote {}", path.display());
    Ok(())
}
