//! Headless coverage for `wolf-config.yaml`'s `remote-wolf` key, read through the public
//! `wolf_core::load_or_create`: each machine it maps answers its own path and a machine it does
//! not map answers none, and a file without the key keeps its other keys.
//!
//! Every file writes non-default font fields, so a section that failed to parse, which falls back
//! to the defaults with no `remote-wolf`, cannot pass as a parsed one. Needs no nvim: everything
//! runs in `tempfile` tempdirs passed to `load_or_create` explicitly.

use std::path::Path;

use tempfile::tempdir;
use wolf_core::config::CONFIG_FILE_NAME;
use wolf_core::{load_or_create, WolfConfig};

/// A non-default font family, so a section that fell back to the defaults is told apart.
const CUSTOM_FONT_FAMILY: &str = "Fira Code";
/// A non-default font size, for the same reason.
const CUSTOM_FONT_SIZE: f64 = 16.0;
/// A non-default line-height, for the same reason.
const CUSTOM_LINE_HEIGHT: f64 = 150.0;

/// The machines the file maps, each with its path: the first sorts before the second.
const MAPPED: [(&str, &str); 2] = [
    ("box.example", "/opt/wolf/bin/wolf"),
    ("me@studio", "/Users/me/.nix-profile/bin/wolf"),
];

/// A machine the file does not map.
const UNMAPPED: &str = "elsewhere";

/// Writes `contents` to `path`, panicking with context on failure.
fn write(path: &Path, contents: &str) {
    std::fs::write(path, contents).unwrap_or_else(|e| panic!("writing {}: {e}", path.display()));
}

/// A `config:` section with the custom font fields, then `extra` as its last lines.
fn config_yaml(extra: &str) -> String {
    format!(
        "config:\n  font-family: \"{CUSTOM_FONT_FAMILY}\"\n  font-size: {}\n  line-height: {}\n\
         {extra}",
        CUSTOM_FONT_SIZE as i64, CUSTOM_LINE_HEIGHT as i64,
    )
}

/// Asserts `cfg` kept the custom font fields, which proves the section parsed rather than
/// falling back to the defaults.
fn assert_fonts_kept(cfg: &WolfConfig, row: &str) {
    assert_eq!(
        (cfg.font_family.as_str(), cfg.font_size, cfg.line_height),
        (CUSTOM_FONT_FAMILY, CUSTOM_FONT_SIZE, CUSTOM_LINE_HEIGHT),
        "{row}: the font fields, as (family, size, line-height), are not the file's, so the \
         section failed to parse and fell back to the defaults"
    );
}

/// K-a. `remote-wolf` maps each machine named to its own path, and a machine it does not name to
/// none.
#[test]
fn remote_wolf_names_a_path_per_machine() {
    let mut extra = "  remote-wolf:\n".to_owned();
    for (machine, path) in MAPPED {
        extra.push_str(&format!("    \"{machine}\": \"{path}\"\n"));
    }
    let dir = tempdir().expect("create temp dir");
    write(&dir.path().join(CONFIG_FILE_NAME), &config_yaml(&extra));
    let cfg = load_or_create(dir.path());

    assert_fonts_kept(&cfg, "a file with remote-wolf");
    for (machine, path) in MAPPED {
        assert_eq!(
            cfg.remote_wolf_for(machine),
            Some(path),
            "remote_wolf_for({machine:?}) must answer the path the file maps it to; None means the \
             key was not read, and another mapped path that the lookup ignores the machine"
        );
    }
    assert_eq!(
        cfg.remote_wolf_for(UNMAPPED),
        None,
        "remote_wolf_for({UNMAPPED:?}), a machine the file does not map, must answer None"
    );
}

/// K-b. A file without `remote-wolf` parses with its other keys and maps no machine.
#[test]
fn a_config_without_remote_wolf_keeps_its_other_keys() {
    let dir = tempdir().expect("create temp dir");
    write(&dir.path().join(CONFIG_FILE_NAME), &config_yaml(""));
    let cfg = load_or_create(dir.path());

    assert_fonts_kept(&cfg, "a file without remote-wolf");
    assert!(
        cfg.remote_wolf.is_empty(),
        "a file without remote-wolf must map no machine; it maps {:?}",
        cfg.remote_wolf
    );
}
