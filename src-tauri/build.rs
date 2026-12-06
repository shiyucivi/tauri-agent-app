use std::{env, path::PathBuf};

fn main() {
    let src = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("src");
    let local = src.join("model_constants.local.rs");
    let template = src.join("model_constants.rs");
    println!("cargo:rerun-if-changed={}", local.display());
    println!("cargo:rerun-if-changed={}", template.display());
    let constants = if local.is_file() { local } else { template };
    println!(
        "cargo:rustc-env=TAURI_AGENT_MODEL_CONSTANTS={}",
        constants.display()
    );
    tauri_build::build()
}
