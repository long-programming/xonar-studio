use std::{env, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=qt");
    if env::var_os("CARGO_FEATURE_DESKTOP").is_none() {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    let exec = PathBuf::from(
        pkg_config::get_variable("Qt6Core", "libexecdir").expect("Qt 6 development tools"),
    );
    let mut build = cc::Build::new();
    build
        .cpp(true)
        .std("c++17")
        .pic(true)
        .include("qt")
        .include(&out);
    let libs = ["Qt6Quick", "Qt6Qml", "Qt6Gui", "Qt6Core", "alsa"];
    for lib in libs {
        let package = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(lib)
            .expect("Qt 6 and ALSA development files required");
        build.includes(package.include_paths);
    }
    for (tool, args) in [
        ("moc", vec!["qt/Observer.h", "-o", "moc_Observer.cpp"]),
        (
            "rcc",
            vec!["-name", "panel", "qt/panel.qrc", "-o", "qrc_panel.cpp"],
        ),
    ] {
        let mut command = Command::new(exec.join(tool));
        command
            .args(&args[..args.len() - 1])
            .arg(out.join(args.last().unwrap()));
        assert!(
            command.status().expect("running Qt build tool").success(),
            "{tool} failed"
        );
    }
    build
        .file("qt/Observer.cpp")
        .file("qt/main.cpp")
        .file(out.join("moc_Observer.cpp"))
        .file(out.join("qrc_panel.cpp"))
        .compile("xonar_qt");
    for lib in libs {
        pkg_config::probe_library(lib).unwrap();
    }
}
