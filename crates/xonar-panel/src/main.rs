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
