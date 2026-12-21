fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        build_desktop_bridge();
    }
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
        // ZIP alignment by the Android Gradle plugin cannot repair ELF
        // segments linked for 4 KiB. Make both 64-bit ABIs work on 16 KiB.
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,max-page-size=16384");
        println!("cargo:rustc-link-arg-cdylib=-Wl,-z,common-page-size=16384");
    }
    tauri_build::build();
}

fn build_desktop_bridge() {
    use std::path::PathBuf;
    use std::process::Command;
    let output = PathBuf::from(std::env::var_os("OUT_DIR").expect("build output directory")).join("desktop.o");
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").expect("target architecture");
    let swift_arch = if arch == "aarch64" { "arm64" } else { &arch };
    let target = format!("{swift_arch}-apple-macos12.0");
    println!("cargo:rerun-if-changed=native/Desktop.swift");
    let status = Command::new("xcrun")
        .args(["swiftc", "-swift-version", "5", "-target", &target, "-O", "-parse-as-library", "-emit-object", "native/Desktop.swift", "-o"])
        .arg(&output).status().expect("run swiftc to build the macOS bridge");
    assert!(status.success(), "macOS bridge failed to compile");
    let swiftc = Command::new("xcrun").args(["--find", "swiftc"]).output().expect("locate swiftc");
    let binary = PathBuf::from(String::from_utf8(swiftc.stdout).expect("swiftc path").trim());
    let library = binary.parent().and_then(|bin| bin.parent()).expect("Swift toolchain directory").join("lib/swift/macosx");
    println!("cargo:rustc-link-search=native={}", library.display());
    println!("cargo:rustc-link-arg={}", output.display());
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    println!("cargo:rustc-link-lib=dylib=swiftCore");
    for framework in ["AppKit", "AVKit", "AVFoundation", "CoreMedia", "UserNotifications", "WebKit"] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }
}
