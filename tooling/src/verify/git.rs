//! What git says about the tree: the files a branch changed, and the content
//! of every file there is.

use crate::project_root;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::process::{Command, Stdio};

fn git(args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(project_root())
        .output()
        .map_err(|error| format!("cannot run git: {error}"))?;
    finished(&args.join(" "), output)
}

fn finished(label: &str, output: std::process::Output) -> Result<String, String> {
    if !output.status.success() {
        return Err(format!(
            "git {label} failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("git {label} printed a path that is not UTF-8: {error}"))
}

/// Paths git printed with `-z`.
fn paths(listing: &str) -> impl Iterator<Item = String> {
    listing
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_owned)
}

/// The files that differ from where this branch left `base`: committed,
/// staged, edited, deleted and untracked ones, a rename as both its names.
pub fn changed_files(base: &str) -> Result<BTreeSet<String>, String> {
    let fork = git(&["merge-base", base, "HEAD"]).map_err(|error| {
        format!("{error}; name the branch to compare with in `--base`, or pass `--full`")
    })?;
    let tracked = git(&["diff", "--name-only", "--no-renames", "-z", fork.trim()])?;
    let untracked = git(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    Ok(paths(&tracked).chain(paths(&untracked)).collect())
}

/// Every file git tracks or would, with the hash of its content.
pub fn tree() -> Result<BTreeMap<String, String>, String> {
    let root = project_root();
    let listing = git(&[
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "-z",
    ])?;
    // A deleted file stays in the index until it is staged, and a path with
    // a newline in it cannot be handed to `--stdin-paths`.
    let files: BTreeSet<String> = paths(&listing)
        .filter(|path| root.join(path).is_file())
        .collect();
    if let Some(path) = files.iter().find(|path| path.contains('\n')) {
        return Err(format!("the file name {path:?} holds a newline"));
    }
    let names = files
        .iter()
        .fold(String::new(), |names, path| names + path + "\n");
    let hashes = hash_object(&["--stdin-paths"], names)?;
    let hashes: Vec<String> = hashes.lines().map(str::to_owned).collect();
    if hashes.len() != files.len() {
        return Err(format!(
            "git hashed {} of {} files",
            hashes.len(),
            files.len()
        ));
    }
    Ok(files.into_iter().zip(hashes).collect())
}

/// A hash of `text`.
pub fn hash(text: String) -> Result<String, String> {
    hash_object(&["--stdin"], text).map(|hash| hash.trim().to_owned())
}

fn hash_object(args: &[&str], input: String) -> Result<String, String> {
    let mut child = Command::new("git")
        .arg("hash-object")
        .args(args)
        .current_dir(project_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("cannot run git: {error}"))?;
    // Git answers while it still reads, so the input is written beside the
    // read or both sides could wait on a full pipe.
    let writer = child
        .stdin
        .take()
        .map(|mut stdin| std::thread::spawn(move || stdin.write_all(input.as_bytes())));
    let output = child
        .wait_with_output()
        .map_err(|error| format!("cannot read git hash-object: {error}"))?;
    let written = writer.map(std::thread::JoinHandle::join);
    let hashes = finished("hash-object", output)?;
    match written {
        Some(Ok(Ok(()))) => Ok(hashes),
        Some(Ok(Err(error))) => Err(format!("cannot write to git hash-object: {error}")),
        Some(Err(_)) | None => Err("git hash-object was given no input".to_owned()),
    }
}
