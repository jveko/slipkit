//! The slipkit command: preview, encode and a virtual printer.

use std::fs;
use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use clap::{Arg, ArgGroup, ArgMatches, Command, value_parser};
use slipkit::{Document, Encoder, Options, Profile, RenderMode, profile};
use slipkit_cli::emu::{Config, Emulator, FileSink};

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
        Some(("emu", args)) => emu(args),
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
        .subcommand(emu_command())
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
                .default_value("generic-80mm")
                .help("Bundled printer profile id, model name or alias"),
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

/// Builds the `emu` subcommand.
fn emu_command() -> Command {
    profile_args(
        Command::new("emu")
            .about("Run a virtual receipt printer")
            .long_about(
                "Run a virtual receipt printer that listens on a TCP port and draws each job it \
                 receives as a PNG under the output folder.\n\n\
                 The printer answers the ESC/POS status queries DLE EOT 1 to 4 and GS r 1, 2, 49 \
                 and 50 when the profile speaks ESC/POS. It does not answer Star status queries: \
                 the StarIO classic driver expects a model handshake and a checked block, and \
                 StarIO10 finds printers over UDP and reads status on port 9101.\n\n\
                 One job logs at most 64 unknown byte runs and 64 status answers, then a line with \
                 the count not shown. A job at the size limit can take about 1 GB of memory and \
                 several seconds to draw, so keep the default loopback bind or lower \
                 --max-job-bytes on a shared network.",
            )
            .arg(
                Arg::new("bind")
                    .long("bind")
                    .value_name("IP")
                    .value_parser(parse_bind)
                    .default_value("127.0.0.1")
                    .help("Address to listen on (0.0.0.0 reaches a phone on the same network)"),
            )
            .arg(
                Arg::new("port")
                    .long("port")
                    .value_name("PORT")
                    .value_parser(value_parser!(u16))
                    .default_value("9100")
                    .help("TCP port to listen on"),
            )
            .arg(
                Arg::new("out")
                    .short('o')
                    .long("out")
                    .value_name("DIR")
                    .default_value("emu-out")
                    .help(
                        "Folder for job images, created if missing and overwritten by a later \
                         session",
                    ),
            )
            .arg(
                Arg::new("idle_ms")
                    .long("idle-ms")
                    .value_name("MS")
                    .value_parser(value_parser!(u64).range(1..))
                    .default_value("500")
                    .help("Silence that ends a job, in milliseconds"),
            )
            .arg(
                Arg::new("connection_idle_ms")
                    .long("connection-idle-ms")
                    .value_name("MS")
                    .value_parser(value_parser!(u64))
                    .default_value("90000")
                    .help(
                        "Silence after which a connection closes, in milliseconds (0 keeps it open)",
                    ),
            )
            .arg(
                Arg::new("max_job_bytes")
                    .long("max-job-bytes")
                    .value_name("BYTES")
                    .value_parser(value_parser!(u64).range(1..))
                    .default_value("8388608")
                    .help("Largest job accepted, in bytes"),
            )
            .arg(
                Arg::new("max_job_ms")
                    .long("max-job-ms")
                    .value_name("MS")
                    .value_parser(value_parser!(u64))
                    .default_value("10000")
                    .help("Longest a job may take, in milliseconds (0 means no limit)"),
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
        return Document::from_json(&json).map_err(|error| format!("standard input: {error}"));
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

/// Runs the `emu` command.
fn emu(matches: &ArgMatches) -> Result<(), String> {
    let (config, out_dir) = emu_config(matches)?;
    let emulator = Emulator::bind(config).map_err(|error| error.to_string())?;
    let addr = emulator.local_addr().map_err(|error| error.to_string())?;
    eprintln!("listening on {addr}");
    let mut sink = FileSink::new(out_dir, std::io::stdout(), std::io::stderr());
    emulator.run(&mut sink).map_err(|error| error.to_string())
}

/// Builds the emulator configuration and its output folder from the arguments.
fn emu_config(matches: &ArgMatches) -> Result<(Config, PathBuf), String> {
    let profile = resolve_profile(matches)?;
    let bind = *matches
        .get_one::<IpAddr>("bind")
        .expect("the bind argument has a default");
    let port = *matches
        .get_one::<u16>("port")
        .expect("the port argument has a default");
    let optional = |ms: u64| (ms > 0).then(|| Duration::from_millis(ms));
    let mut config = Config::new(
        profile,
        PathBuf::from(
            matches
                .get_one::<String>("out")
                .expect("the out argument has a default"),
        ),
    );
    config.bind = SocketAddr::new(bind, port);
    config.idle = Duration::from_millis(
        *matches
            .get_one::<u64>("idle_ms")
            .expect("the idle-ms argument has a default"),
    );
    config.connection_idle = optional(
        *matches
            .get_one::<u64>("connection_idle_ms")
            .expect("the connection-idle-ms argument has a default"),
    );
    config.max_job_bytes = usize::try_from(
        *matches
            .get_one::<u64>("max_job_bytes")
            .expect("the max-job-bytes argument has a default"),
    )
    .map_err(|error| format!("--max-job-bytes: {error}"))?;
    config.max_job_time = optional(
        *matches
            .get_one::<u64>("max_job_ms")
            .expect("the max-job-ms argument has a default"),
    );
    let out_dir = config.out_dir.clone();
    Ok((config, out_dir))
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

/// Parses the `--bind` value as an IP address.
fn parse_bind(text: &str) -> Result<IpAddr, std::net::AddrParseError> {
    text.parse()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn emu_config_from(args: &[&str]) -> (Config, PathBuf) {
        let mut all = vec![String::from("slipkit"), String::from("emu")];
        all.extend(args.iter().map(|arg| String::from(*arg)));
        let matches = command().try_get_matches_from(all).unwrap();
        let Some(("emu", matches)) = matches.subcommand() else {
            panic!("the emu subcommand did not parse");
        };
        emu_config(matches).unwrap()
    }

    #[test]
    fn every_emulator_flag_reaches_the_configuration() {
        let (config, out_dir) = emu_config_from(&[
            "--idle-ms",
            "250",
            "--connection-idle-ms",
            "7000",
            "--max-job-bytes",
            "4096",
            "--max-job-ms",
            "2000",
            "--profile",
            "TM-T88V",
            "--bind",
            "0.0.0.0",
            "--port",
            "9999",
            "--out",
            "some-dir",
        ]);
        assert_eq!(config.idle, Duration::from_millis(250));
        assert_eq!(config.connection_idle, Some(Duration::from_secs(7)));
        assert_eq!(config.max_job_bytes, 4096);
        assert_eq!(config.max_job_time, Some(Duration::from_secs(2)));
        assert_eq!(config.profile.id, "TM-T88V");
        assert_eq!(config.bind, SocketAddr::from(([0, 0, 0, 0], 9999)));
        assert_eq!(config.out_dir, PathBuf::from("some-dir"));
        assert_eq!(out_dir, PathBuf::from("some-dir"));
    }

    #[test]
    fn zero_connection_and_job_limits_mean_none() {
        let (config, _) = emu_config_from(&["--connection-idle-ms", "0", "--max-job-ms", "0"]);
        assert_eq!(config.connection_idle, None);
        assert_eq!(config.max_job_time, None);
    }

    #[test]
    fn the_default_profile_is_the_bundled_80mm_profile() {
        let (config, out_dir) = emu_config_from(&["--port", "0"]);
        assert_eq!(config.profile.id, "generic-80mm");
        assert_eq!(config.bind, SocketAddr::from(([127, 0, 0, 1], 0)));
        assert_eq!(out_dir, PathBuf::from("emu-out"));
    }
}
