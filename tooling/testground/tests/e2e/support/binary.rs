//! The evenframe CLI built from this checkout.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// The evenframe binary cargo built with these tests: it builds the binary
/// whenever the `evenframe` crate's own `cli` test is part of the run.
pub fn evenframe() -> &'static Path {
    static BINARY: OnceLock<PathBuf> = OnceLock::new();
    BINARY.get_or_init(|| {
        let target = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .parent()
            .expect("cargo's test directory sits in the target directory");
        let binary = target.join("debug/evenframe");
        assert_current(&binary);
        binary
    })
}

/// Panics unless `binary` is newer than every source cargo says it was
/// built from, so no test runs an earlier build.
fn assert_current(binary: &Path) {
    let modified = |path: &Path| {
        fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .unwrap_or_else(|error| {
                panic!(
                    "reading {}: {error}. Run these tests with `pixi run test-e2e`, \
                     which builds the evenframe binary too",
                    path.display()
                )
            })
    };
    let built = modified(binary);
    let record = binary.with_extension("d");
    let sources = fs::read_to_string(&record)
        .unwrap_or_else(|error| panic!("reading {}: {error}", record.display()));
    let (_, sources) = sources
        .split_once(": ")
        .unwrap_or_else(|| panic!("{} lists no sources", record.display()));
    // A space inside a path is written as `\ `.
    for source in sources.trim_end().replace("\\ ", "\0").split(' ') {
        let source = PathBuf::from(source.replace('\0', " "));
        assert!(
            modified(&source) <= built,
            "{} changed after the evenframe binary was built. Run these tests with \
             `pixi run test-e2e`, which builds it again",
            source.display()
        );
    }
}
