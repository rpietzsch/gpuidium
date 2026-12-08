//! 1. Build stamp: `GPUIDIUM_BUILD` = `git describe --always --dirty --tags` of this
//!    repository (shown in Manage > Settings). See `build_stamp`.
//! 2. Windows (MSVC): embed the app icon as icon resource 1, which GPUI loads for the window
//!    and taskbar and Explorer shows for the .exe. The `.res` file is written directly from
//!    the PNG assets (PNG icon entries, Windows Vista+), so no resource compiler is needed.

use std::path::{Path, PathBuf};
use std::process::Command;

const SIZES: [u32; 3] = [32, 64, 128];

fn main() {
    println!("cargo:rustc-env=GPUIDIUM_BUILD={}", build_stamp());
    for size in SIZES {
        println!("cargo:rerun-if-changed=assets/icon-{size}.png");
    }
    let windows = std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    if !(windows && msvc) {
        return;
    }
    let pngs: Vec<Vec<u8>> = SIZES
        .iter()
        .map(|s| std::fs::read(format!("assets/icon-{s}.png")).expect("icon PNG"))
        .collect();
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icon.res");
    std::fs::write(&out, icon_res(&pngs)).expect("write icon.res");
    // Only the app binaries; the spike/test binaries keep the default icon either way.
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

/// The build's version stamp, in this order:
/// 1. `GPUIDIUM_BUILD_VERSION` if set (packagers building from an archive without `.git`);
/// 2. `git describe --always --dirty --tags`, but only if the workspace root is itself the top
///    of a git work tree (an unpacked source tarball inside some other repository, as in
///    `makepkg`'s `src/`, must not pick up that repository's version);
/// 3. `v<crate version>`, the tag name a release tarball was made from.
///
/// The script reruns when the checked-out commit or a ref/tag changes, and when sources or
/// manifests change (so `-dirty` appears and disappears with code edits). Edits to files outside
/// the watched paths (e.g. docs) do not restamp until the next rebuild for another reason.
fn build_stamp() -> String {
    println!("cargo:rerun-if-env-changed=GPUIDIUM_BUILD_VERSION");
    if let Ok(v) = std::env::var("GPUIDIUM_BUILD_VERSION")
        && !v.trim().is_empty()
    {
        return v.trim().to_string();
    }
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let root = manifest.join("../..");
    for watched in [
        manifest.join("src"),
        manifest.join("Cargo.toml"),
        root.join("crates/gpuidium-core/src"),
        root.join("crates/gpuidium-core/Cargo.toml"),
        root.join("Cargo.toml"),
        root.join("Cargo.lock"),
    ] {
        println!("cargo:rerun-if-changed={}", watched.display());
    }
    let fallback = format!("v{}", std::env::var("CARGO_PKG_VERSION").unwrap());
    let git = |args: &[&str]| -> Option<String> {
        let out = Command::new("git")
            .args(args)
            .current_dir(&root)
            .output()
            .ok()?;
        let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (out.status.success() && !s.is_empty()).then_some(s)
    };
    let same_dir = |a: &Path, b: &Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    match git(&["rev-parse", "--show-toplevel"]) {
        Some(top) if same_dir(Path::new(&top), &root) => {}
        _ => return fallback,
    }
    // HEAD and the index live in the (worktree's) git dir; refs and tags in the common dir.
    if let (Some(git_dir), Some(common)) = (
        git(&["rev-parse", "--absolute-git-dir"]),
        git(&["rev-parse", "--git-common-dir"]),
    ) {
        let common = root.join(common); // relative paths are relative to `root`
        for watched in [
            Path::new(&git_dir).join("HEAD"),
            common.join("refs"),
            common.join("packed-refs"),
        ] {
            // A missing path would make cargo rerun the script on every build.
            if watched.exists() {
                println!("cargo:rerun-if-changed={}", watched.display());
            }
        }
    }
    git(&["describe", "--always", "--dirty", "--tags"]).unwrap_or(fallback)
}

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;

/// A `.res` file: an empty header entry, one RT_ICON per image (ids 1..), and RT_GROUP_ICON 1.
fn icon_res(pngs: &[Vec<u8>]) -> Vec<u8> {
    let mut res = Vec::new();
    entry(&mut res, 0, 0, 0, &[]);
    for (i, png) in pngs.iter().enumerate() {
        entry(&mut res, RT_ICON, i as u16 + 1, 0x1010, png);
    }
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes()); // reserved
    group.extend_from_slice(&1u16.to_le_bytes()); // type: icon
    group.extend_from_slice(&(pngs.len() as u16).to_le_bytes());
    for (i, (png, size)) in pngs.iter().zip(SIZES).enumerate() {
        let dim = if size >= 256 { 0 } else { size as u8 };
        group.extend_from_slice(&[dim, dim, 0, 0]); // width, height, colours, reserved
        group.extend_from_slice(&1u16.to_le_bytes()); // planes
        group.extend_from_slice(&32u16.to_le_bytes()); // bits per pixel
        group.extend_from_slice(&(png.len() as u32).to_le_bytes());
        group.extend_from_slice(&(i as u16 + 1).to_le_bytes()); // RT_ICON id
    }
    entry(&mut res, RT_GROUP_ICON, 1, 0x1030, &group);
    res
}

/// One resource with numeric type and name, language neutral, padded to 4 bytes.
fn entry(res: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    let header_size = 32u32;
    res.extend_from_slice(&(data.len() as u32).to_le_bytes());
    res.extend_from_slice(&header_size.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&kind.to_le_bytes());
    res.extend_from_slice(&[0xff, 0xff]);
    res.extend_from_slice(&name.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes()); // data version
    res.extend_from_slice(&flags.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes()); // language: neutral
    res.extend_from_slice(&0u32.to_le_bytes()); // version
    res.extend_from_slice(&0u32.to_le_bytes()); // characteristics
    res.extend_from_slice(data);
    while !res.len().is_multiple_of(4) {
        res.push(0);
    }
}
