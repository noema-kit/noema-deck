//! Builds the interface, which the app holds inside itself, then the app.

use std::{path::Path, process::Command};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for source in [
        "index.html",
        "package.json",
        "package-lock.json",
        "public",
        "src",
        "themes",
        "tsconfig.json",
        "vite.config.ts",
    ] {
        println!("cargo:rerun-if-changed={}", root.join("ui").join(source).display());
    }
    println!("cargo:rerun-if-changed={}", root.join("scripts/ui.sh").display());
    let built = Command::new("sh").arg("scripts/ui.sh").current_dir(&root).status();
    assert!(
        built.is_ok_and(|status| status.success()),
        "The interface did not build. It needs Node.js: run scripts/ui.sh to see why."
    );
    tauri_build::build();
}
