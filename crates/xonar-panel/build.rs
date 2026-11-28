use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
};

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
        .define(
            "XONAR_STUDIO_VERSION",
            concat!("\"", env!("CARGO_PKG_VERSION"), "\""),
        )
        .pic(true)
        .include("qt")
        .include(&out);
    // KDE Frameworks installs this header below its prefix and ships a CMake
    // target, without a pkg-config module. Support separate Qt/KF installations.
    println!("cargo:rerun-if-env-changed=CMAKE_PREFIX_PATH");
    let qt_prefix =
        PathBuf::from(pkg_config::get_variable("Qt6Core", "prefix").expect("Qt 6 prefix"));
    let qt_libdir =
        PathBuf::from(pkg_config::get_variable("Qt6Core", "libdir").expect("Qt 6 libdir"));
    let prefixes = env::var_os("CMAKE_PREFIX_PATH").unwrap_or_default();
    let include = Path::new("include/KF6/KStatusNotifierItem");
    let kde_prefix = env::split_paths(&prefixes)
        .filter(|p| !p.as_os_str().is_empty())
        .chain([
            qt_prefix.clone(),
            PathBuf::from("/usr/local"),
            PathBuf::from("/usr"),
        ])
        .find(|p| p.join(include).join("KStatusNotifierItem").is_file())
        .expect(
            "KDE Frameworks 6 StatusNotifierItem development files (libkf6statusnotifieritem-dev)",
        );
    build.include(kde_prefix.join(include));
    if env::var("PROFILE").as_deref() == Ok("release") {
        // Qt and KF inline diagnostics can embed __FILE__ from a local SDK.
        let qt_headers = pkg_config::get_variable("Qt6Core", "includedir").expect("Qt 6 headers");
        build.flag(format!("-ffile-prefix-map={qt_headers}=/include/qt6"));
        build.flag(format!(
            "-ffile-prefix-map={}=/include/KF6/KStatusNotifierItem",
            kde_prefix.join(include).display()
        ));
    }
    // Debian uses lib/<multiarch>, other installations commonly use lib or lib64.
    for subdir in qt_libdir
        .strip_prefix(&qt_prefix)
        .ok()
        .into_iter()
        .chain([Path::new("lib"), Path::new("lib64")])
    {
        let lib = kde_prefix.join(subdir);
        if lib.join("libKF6StatusNotifierItem.so").is_file() {
            println!("cargo:rustc-link-search=native={}", lib.display());
            break;
        }
    }
    let libs = [
        "Qt6Quick",
        "Qt6Qml",
        "Qt6Widgets",
        "Qt6DBus",
        "Qt6Gui",
        "Qt6Core",
        "alsa",
    ];
    for lib in libs {
        let package = pkg_config::Config::new()
            .cargo_metadata(false)
            .probe(lib)
            .expect("Qt 6 and ALSA development files required");
        build.includes(package.include_paths);
    }
    for (tool, args) in [
        ("moc", vec!["qt/Observer.h", "-o", "moc_Observer.cpp"]),
        ("moc", vec!["qt/Desktop.h", "-o", "moc_Desktop.cpp"]),
        (
            "moc",
            vec!["qt/MockControls.h", "-o", "moc_MockControls.cpp"],
        ),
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
        .file("qt/MockControls.cpp")
        .file(out.join("moc_MockControls.cpp"))
        .file("qt/Desktop.cpp")
        .file(out.join("moc_Desktop.cpp"))
        .file("qt/main.cpp")
        .file(out.join("moc_Observer.cpp"))
        .file(out.join("qrc_panel.cpp"))
        .compile("xonar_qt");
    println!("cargo:rustc-link-lib=KF6StatusNotifierItem");
    for lib in libs {
        pkg_config::probe_library(lib).unwrap();
    }
}
