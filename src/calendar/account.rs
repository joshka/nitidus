//! Where the calendars are, as the settings say.

use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Deserialize;

/// The `[calendar]` table of the settings.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct CalendarAccount {
    /// The address of the `CalDAV` server.
    pub server: String,

    /// Who signs in.
    pub username: String,

    /// What they sign in with.
    pub password: Password,
}

/// A password, by the command that prints it, so that the settings never hold it.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Password {
    /// The command, for a shell.
    pub command: String,
}

impl CalendarAccount {
    /// What the events kept from it are kept under.
    pub fn source(&self) -> String {
        format!("{} {}", self.username, self.server)
    }
}

impl Password {
    /// Runs the command and answers the first line it prints.
    ///
    /// # Errors
    ///
    /// Fails with what the command says, never with what it prints, as that may be the password.
    pub fn read(&self) -> Result<String> {
        let output = Command::new("sh").arg("-c").arg(&self.command).output();
        let output = output.context("run the calendar's password command")?;
        if !output.status.success() {
            let said = String::from_utf8_lossy(&output.stderr);
            bail!("the calendar's password command failed: {}", said.trim());
        }
        let printed = String::from_utf8(output.stdout);
        let printed = printed.ok().context("the calendar's password isn't text")?;
        match printed.lines().next() {
            Some(password) if !password.is_empty() => Ok(password.to_owned()),
            _ => bail!("the calendar's password command printed nothing"),
        }
    }
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;

    /// What the password command `command` gives.
    fn read(command: &str) -> Result<String> {
        let command = command.to_owned();
        Password { command }.read()
    }

    #[test]
    fn a_password_is_the_first_line_printed() {
        let password = read("printf 'open sesame\\nmore\\n'").expect("a password");

        assert_eq!(password, "open sesame");
    }

    #[rstest]
    #[case::failing("echo hunter2; echo no such key >&2; exit 1", "no such key")]
    #[case::silent("true", "printed nothing")]
    fn a_command_without_a_password_says_why(#[case] command: &str, #[case] why: &str) {
        let error = read(command).expect_err("a refusal").to_string();

        assert!(error.contains(why) && !error.contains("hunter2"), "{error}");
    }
}
