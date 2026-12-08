//! The slipkit command: preview, encode and a virtual printer.

use std::fs;
use std::io::{Read, Write};
use std::process::ExitCode;

use clap::{Arg, ArgGroup, ArgMatches, Command, value_parser};
use slipkit::{Document, Encoder, Options, Profile, RenderMode, profile};

/// Runs one command and reports the process outcome.
///
/// A successful run exits 0. A runtime failure prints `slipkit: ` and the
/// reason to standard error and exits 1. Argument errors are handled by
/// [`Command::get_matches`], which exits 2 and prints usage.
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("slipkit: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Parses the arguments and dispatches the selected command.
fn run() -> Result<(), String> {
    let matches = command().get_matches();
    match matches.subcommand() {
        Some(("preview", args)) => preview(args),
        Some(("encode", args)) => encode(args),
        _ => Err(String::from("a subcommand is required")),
    }
}

/// Builds the command line: the program metadata and its subcommands.
fn command() -> Command {
    Command::new("slipkit")
        .version(env!("CARGO_PKG_VERSION"))
        .about("Preview and encode receipt documents, and run a virtual receipt printer")
        .subcommand_required(true)
        .arg_required_else_help(true)
        .subcommand(preview_command())
        .subcommand(encode_command())
}

/// Adds the arguments that select the profile to `command`.
///
/// The three sources are one group, so only one can be given. `--width-dots`
/// changes the size of the generic profile and needs `--protocol` to name it.
fn profile_args(command: Command) -> Command {
    command
        .arg(
            Arg::new("profile")
                .long("profile")
                .value_name("NAME")
                .help("Bundled profile id or model name"),
        )
        .arg(
            Arg::new("profile_json")
                .long("profile-json")
                .value_name("FILE")
                .help("Profile as a JSON file"),
        )
        .arg(
            Arg::new("protocol")
                .long("protocol")
                .value_name("PROTOCOL")
                .value_parser(["escpos", "starprnt"])
                .help("Generic profile with this protocol"),
        )
        .arg(
            Arg::new("width_dots")
                .long("width-dots")
                .value_name("DOTS")
                .value_parser(value_parser!(u16).range(1..))
                .requires("protocol")
                .help("Paper width in dots for the generic profile (default 576)"),
        )
        .group(
            ArgGroup::new("profile_source")
                .args(["profile", "profile_json", "protocol"])
                .multiple(false),
        )
}

/// Builds the `preview` subcommand.
fn preview_command() -> Command {
    profile_args(
        Command::new("preview")
            .about("Draw the document as a PNG preview")
            .arg(
                Arg::new("doc")
                    .value_name("DOC")
                    .required(true)
                    .help("Receipt document as JSON, or - for standard input"),
            )
            .arg(
                Arg::new("out")
                    .short('o')
                    .long("out")
                    .value_name("FILE")
                    .help("Write the PNG to this file instead of standard output"),
            )
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_name("MODE")
                    .value_parser(["auto", "native", "raster"])
                    .help("How each band becomes printer commands"),
            )
            .arg(
                Arg::new("options")
                    .long("options")
                    .value_name("FILE")
                    .help("Options as a JSON file"),
            ),
    )
}

/// Builds the `encode` subcommand.
fn encode_command() -> Command {
    profile_args(
        Command::new("encode")
            .about("Print the document as printer bytes")
            .arg(
                Arg::new("doc")
                    .value_name("DOC")
                    .required(true)
                    .help("Receipt document as JSON, or - for standard input"),
            )
            .arg(
                Arg::new("out")
                    .short('o')
                    .long("out")
                    .value_name("FILE")
                    .help("Write the bytes to this file instead of standard output"),
            )
            .arg(
                Arg::new("mode")
                    .long("mode")
                    .value_name("MODE")
                    .value_parser(["auto", "native", "raster"])
                    .help("How each band becomes printer commands"),
            )
            .arg(
                Arg::new("options")
                    .long("options")
                    .value_name("FILE")
                    .help("Options as a JSON file"),
            )
            .arg(
                Arg::new("report")
                    .long("report")
                    .value_name("FILE")
                    .help("Write the encode report to this JSON file"),
            ),
    )
}

/// Resolves the profile from the arguments.
///
/// `--profile-json` is read first, then `--protocol` builds a generic profile,
/// and otherwise the bundled profile `--profile` names is found. The default is
/// the bundled 80 mm profile.
fn resolve_profile(matches: &ArgMatches) -> Result<Profile, String> {
    if let Some(path) = matches.get_one::<String>("profile_json") {
        let json = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
        return Profile::from_json(&json).map_err(|error| format!("{path}: {error}"));
    }
    if let Some(protocol) = matches.get_one::<String>("protocol") {
        let width = matches.get_one::<u16>("width_dots").copied().unwrap_or(576);
        return profile::generic(width, parse_protocol(protocol))
            .map_err(|error| error.to_string());
    }
    let name = matches
        .get_one::<String>("profile")
        .map(String::as_str)
        .unwrap_or("generic-80mm");
    profile::find(name).map_err(|error| error.to_string())
}

/// Resolves the options from the arguments.
///
/// `--options` supplies the options and `--mode` overwrites its mode, so the
/// flag wins over the file.
fn resolve_options(matches: &ArgMatches) -> Result<Options, String> {
    let mut options = match matches.get_one::<String>("options") {
        Some(path) => {
            let json = fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?;
            Options::from_json(&json).map_err(|error| format!("{path}: {error}"))?
        }
        None => Options::default(),
    };
    if let Some(mode) = matches.get_one::<String>("mode") {
        options.mode = parse_mode(mode);
    }
    Ok(options)
}

/// Reads the document from `doc`, or from standard input when it is `-`.
fn read_document(matches: &ArgMatches) -> Result<Document, String> {
    let path = matches
        .get_one::<String>("doc")
        .expect("the document argument is required");
    let json = if path == "-" {
        let mut json = String::new();
        std::io::stdin()
            .read_to_string(&mut json)
            .map_err(|error| format!("standard input: {error}"))?;
        json
    } else {
        fs::read_to_string(path).map_err(|error| format!("{path}: {error}"))?
    };
    Document::from_json(&json).map_err(|error| format!("{path}: {error}"))
}

/// Writes `bytes` to `--out`, or to standard output when it is absent.
fn write_output(matches: &ArgMatches, bytes: &[u8]) -> Result<(), String> {
    match matches.get_one::<String>("out") {
        Some(path) => fs::write(path, bytes).map_err(|error| format!("{path}: {error}")),
        None => {
            let mut stdout = std::io::stdout().lock();
            stdout
                .write_all(bytes)
                .and_then(|()| stdout.flush())
                .map_err(|error| format!("standard output: {error}"))
        }
    }
}

/// Runs the `preview` command.
fn preview(matches: &ArgMatches) -> Result<(), String> {
    let document = read_document(matches)?;
    let profile = resolve_profile(matches)?;
    let options = resolve_options(matches)?;
    let png = Encoder::new(&profile)
        .options(options)
        .preview(&document)
        .map_err(|error| error.to_string())?;
    write_output(matches, &png)
}

/// Runs the `encode` command.
fn encode(matches: &ArgMatches) -> Result<(), String> {
    let document = read_document(matches)?;
    let profile = resolve_profile(matches)?;
    let options = resolve_options(matches)?;
    let output = Encoder::new(&profile)
        .options(options)
        .encode(&document)
        .map_err(|error| error.to_string())?;
    write_output(matches, &output.bytes)?;
    match matches.get_one::<String>("report") {
        Some(path) => {
            let json = serde_json::to_string_pretty(&output.report)
                .map_err(|error| error.to_string())?
                + "\n";
            fs::write(path, json).map_err(|error| format!("{path}: {error}"))
        }
        None => {
            eprintln!(
                "{} raster bands, {} substitutions, {} bytes",
                output.report.raster_bands.len(),
                output.report.substitutions.len(),
                output.bytes.len()
            );
            Ok(())
        }
    }
}

/// Maps the `--protocol` value to a protocol.
fn parse_protocol(name: &str) -> profile::Protocol {
    match name {
        "starprnt" => profile::Protocol::StarPrnt,
        _ => profile::Protocol::EscPos,
    }
}

/// Maps the `--mode` value to a render mode.
fn parse_mode(name: &str) -> RenderMode {
    match name {
        "native" => RenderMode::Native,
        "raster" => RenderMode::Raster,
        _ => RenderMode::Auto,
    }
}
