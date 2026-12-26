//! The outside world nitidus hands off to: the user's editor, the system's opener, and the
//! places files go.

use std::env;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, Result, bail};

/// The opener command on this platform.
const OPENER: &str = if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

/// Opens `path` in `$VISUAL`, then `$EDITOR`, then `vi`, and waits for it to exit.
///
/// The editor value is a shell word list (`vim -Nu NONE`), so it runs through `sh` with the path
/// passed as an argument, never spliced into the command.
pub fn edit(path: &Path) -> Result<()> {
    let editor = env::var("VISUAL")
        .or_else(|_| env::var("EDITOR"))
        .unwrap_or_else(|_| "vi".into());
    let status = Command::new("sh")
        .args(["-c", &format!("{editor} \"$1\""), "nitidus-editor"])
        .arg(path)
        .status()
        .with_context(|| format!("run editor {editor:?}"))?;
    if !status.success() {
        bail!("editor exited with {status}");
    }
    Ok(())
}

/// Opens a file or URL with the system's opener, without waiting.
pub fn open(target: &str) -> Result<()> {
    let opener = Command::new(OPENER)
        .arg(target)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    opener.with_context(|| format!("run {OPENER}"))?;
    Ok(())
}

/// Runs the user's `command` with a notification's title and text as its arguments, without
/// waiting. Both come from mail, so they are never spliced into the command.
pub fn notify(command: &str, title: &str, text: &str) -> Result<()> {
    let run = Command::new("sh")
        .args([
            "-c",
            &format!("{command} \"$@\""),
            "nitidus-notify",
            title,
            text,
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();
    run.with_context(|| format!("run {command:?}"))?;
    Ok(())
}

/// Copies `text` to the clipboard through the terminal (OSC 52), which also works over SSH.
pub fn copy(text: &str) -> Result<()> {
    let mut out = std::io::stdout().lock();
    write!(out, "\x1b]52;c;{}\x07", base64(text.as_bytes()))
        .and_then(|()| out.flush())
        .context("write to the terminal's clipboard")
}

/// `bytes` in base64, padded.
fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let encode = |chunk: &[u8]| {
        let byte = |index: usize| u32::from(chunk.get(index).copied().unwrap_or_default());
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        let sextet = |index: usize| {
            let value = (bits >> (18 - 6 * index)) & 63;
            char::from(ALPHABET[value as usize])
        };
        (0..4)
            .map(|index| {
                if index > chunk.len() {
                    '='
                } else {
                    sextet(index)
                }
            })
            .collect::<String>()
    };
    bytes.chunks(3).map(encode).collect()
}

/// `path` with a leading `~/` replaced by the home directory.
pub fn expand_home(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), env::var_os("HOME")) {
        (Some(rest), Some(home)) => Path::new(&home).join(rest),
        _ => PathBuf::from(path),
    }
}

/// Where saved attachments go: `$NITIDUS_DOWNLOADS`, else `~/Downloads`.
pub fn downloads_dir() -> PathBuf {
    let configured = env::var_os("NITIDUS_DOWNLOADS").map(PathBuf::from);
    let home = || env::var_os("HOME").map(|home| PathBuf::from(home).join("Downloads"));
    configured.or_else(home).unwrap_or_else(env::temp_dir)
}

/// A private scratch directory for files opened from message `id`.
pub fn scratch_dir(id: &str) -> Result<PathBuf> {
    let dir = env::temp_dir().join("nitidus").join(id);
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::whole("482", "NDgy")]
    #[case::two_over("48291", "NDgyOTE=")]
    #[case::one_over("4829", "NDgyOQ==")]
    fn base64_pads_to_whole_groups(#[case] text: &str, #[case] encoded: &str) {
        assert_eq!(base64(text.as_bytes()), encoded);
    }

    #[rstest]
    #[case::home("~/notes.txt", true)]
    #[case::absolute("/tmp/notes.txt", false)]
    #[case::tilde_user("~bob/notes.txt", false)]
    fn only_a_leading_tilde_slash_means_home(#[case] path: &str, #[case] from_home: bool) {
        let home = env::var_os("HOME").map_or_else(PathBuf::new, PathBuf::from);

        let expanded = expand_home(path);

        let expected = if from_home {
            home.join("notes.txt")
        } else {
            PathBuf::from(path)
        };
        assert_eq!(expanded, expected);
    }
}
