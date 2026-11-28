mod mock_worker;
mod profile_files;
use std::{
    ffi::{CString, c_char},
    os::unix::ffi::OsStrExt,
    path::Path,
    process::ExitCode,
};

unsafe extern "C" {
    fn panel_run(argc: i32, argv: *mut *mut c_char) -> i32;
}

fn main() -> ExitCode {
    // The Qt host executes its own binary in a short-lived worker process.
    // Discovery and graph timeouts never block the UI or its event monitors.
    let args: Vec<_> = std::env::args_os().collect();
    if matches!(
        args.get(1).and_then(|v| v.to_str()),
        Some("--hardware-settings" | "--apply-hardware-setting" | "--apply-headphone-gain")
    ) {
        return match hardware_command(&args[1..]) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    if args.get(1).is_some_and(|s| s == "--mock-worker") {
        let path = match &args[2..] {
            [] => None,
            [path] => Some(Path::new(path)),
            _ => return 2.into(),
        };
        return match mock_worker::run(path) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    if args.len() == 2 && args[1] == "--observe" {
        println!("{}", xonar_panel::observe());
        return ExitCode::SUCCESS;
    }
    if args.get(1).is_some_and(|s| s == "--snapshot") {
        let (mock, path) = match &args[2..] {
            [] => (false, None),
            [s] if s == "--mock" => (true, None),
            [s, p] if s == "--mock-file" => (true, Some(Path::new(p))),
            _ => return 2.into(),
        };
        return match xonar_panel::snapshot(mock, path) {
            Ok(v) => {
                println!("{v}");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{e:#}");
                ExitCode::FAILURE
            }
        };
    }
    let args: Vec<_> = args
        .iter()
        .map(|s| CString::new(s.as_bytes()).unwrap())
        .collect();
    // QApplication is permitted to modify argv. Each buffer remains live until it returns.
    let mut bytes: Vec<_> = args.into_iter().map(CString::into_bytes_with_nul).collect();
    let mut ptrs: Vec<_> = bytes.iter_mut().map(|s| s.as_mut_ptr().cast()).collect();
    let argc = ptrs.len() as i32;
    ptrs.push(std::ptr::null_mut());
    (unsafe { panel_run(argc, ptrs.as_mut_ptr()) } as u8).into()
}

fn hardware_command(args: &[std::ffi::OsString]) -> anyhow::Result<()> {
    use anyhow::{Context, ensure};
    use std::io::Read;
    use xonar_discovery::hardware_settings;
    match args {
        [op, slot, id] if op == "--hardware-settings" => {
            let view = hardware_settings::inspect(
                slot.to_str().context("Invalid slot")?,
                id.to_str().context("Invalid card ID")?,
            )?;
            println!("{}", serde_json::to_string(&view)?);
        }
        [op] if op == "--apply-hardware-setting" || op == "--apply-headphone-gain" => {
            let mut bytes = Vec::new();
            std::io::stdin()
                .lock()
                .take(16385)
                .read_to_end(&mut bytes)?;
            ensure!(bytes.len() <= 16384, "Hardware request is too large");
            if op == "--apply-headphone-gain" {
                let outcome = hardware_settings::apply_gain(serde_json::from_slice(&bytes)?)?;
                if matches!(outcome, hardware_settings::GainOutcome::WaitingForIdle) {
                    println!("waiting-for-idle");
                }
            } else {
                hardware_settings::apply(serde_json::from_slice(&bytes)?)?;
            }
        }
        _ => anyhow::bail!("Invalid hardware settings arguments"),
    }
    Ok(())
}
