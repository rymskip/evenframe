//! The testground's test plugins, built for WASM from their source, so a
//! test never loads a stale or missing build.

use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

/// Builds every plugin under `test_plugins/`, once per test run, and returns
/// the `.wasm` of the one called `name`.
pub fn build_plugin(name: &str) -> PathBuf {
    static BUILT: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    let directory = BUILT
        .get_or_init(build)
        .as_ref()
        .unwrap_or_else(|problem| panic!("{problem}"));
    let wasm = directory.join(format!("{name}.wasm"));
    assert!(wasm.exists(), "no plugin was built at {}", wasm.display());
    wasm
}

/// Builds the plugins and returns the directory they were written to.
fn build() -> Result<PathBuf, String> {
    let workspace = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("test_plugins");
    let status = Command::new("cargo")
        .args(["build", "--workspace", "--release"])
        .args(["--target", "wasm32-unknown-unknown"])
        .current_dir(&workspace)
        .env("RUSTFLAGS", "-D warnings")
        .status()
        .map_err(|error| format!("cargo should run to build the test plugins: {error}"))?;
    if !status.success() {
        return Err("building the test plugins failed. They need the \
                    wasm32-unknown-unknown target: \
                    `rustup target add wasm32-unknown-unknown`"
            .to_owned());
    }
    Ok(workspace.join("target/wasm32-unknown-unknown/release"))
}
