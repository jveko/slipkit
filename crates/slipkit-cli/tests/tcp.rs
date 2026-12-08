//! Printing to the virtual printer over TCP.
mod common;

use slipkit::{Encoder, Printer, RenderMode, profile};

use common::{document, emu_config, next_job, run_recording};

#[test]
fn a_printed_job_draws_the_library_preview() {
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::by_id(name).unwrap();
        let doc = document();
        let expected = Encoder::new(&profile).preview(&doc).unwrap();
        let expected_report = Encoder::new(&profile).encode(&doc).unwrap().report;
        let config = emu_config(name, &format!("print-{name}"));
        run_recording(config, |addr, events| {
            let mut printer = Printer::tcp(&addr.to_string(), profile.clone()).unwrap();
            let report = printer.print(&doc).unwrap();
            let job = next_job(events);
            assert_eq!(job.png, expected);
            assert_eq!(report, expected_report);
        });
    }
}

#[test]
fn raw_bytes_draw_the_library_preview() {
    let profile = profile::by_id("TM-T88V").unwrap();
    let doc = document();
    let bytes = Encoder::new(&profile).encode(&doc).unwrap().bytes;
    let expected = Encoder::new(&profile).preview(&doc).unwrap();
    let config = emu_config("TM-T88V", "raw-TM-T88V");
    run_recording(config, |addr, events| {
        let mut printer = Printer::tcp(&addr.to_string(), profile.clone()).unwrap();
        printer.print_raw(&bytes).unwrap();
        let job = next_job(events);
        assert_eq!(job.png, expected);
    });
}

#[test]
fn options_apply_to_a_printed_job() {
    for name in ["TM-T88V", "TSP100IV", "generic-80mm"] {
        let profile = profile::by_id(name).unwrap();
        let doc = document();
        let expected = Encoder::new(&profile)
            .mode(RenderMode::Raster)
            .preview(&doc)
            .unwrap();
        let config = emu_config(name, &format!("mode-{name}"));
        run_recording(config, |addr, events| {
            let mut printer = Printer::tcp(&addr.to_string(), profile.clone())
                .unwrap()
                .mode(RenderMode::Raster);
            printer.print(&doc).unwrap();
            let job = next_job(events);
            assert_eq!(job.png, expected);
        });
    }
}
