//! Telling a lost connection from a refusal, so what was asked can be tried again.
//!
//! Himalaya has no code for this. Its transports give every connection they open the context
//! `connect <host>`, so an error with that context means nothing was asked of the server yet. Once
//! connected, a lost connection shows only as the operating system's words for it, as a stream that
//! ended early, or as one its reader gave up on after a minute without a byte.

/// How far a failed request got.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    /// The backend answered, and refused.
    Refused,

    /// The connection was lost on the way, so the backend may or may not have done it.
    Lost,

    /// There was no connection to begin with, so nothing was done.
    Unreached,
}

/// How a connection being opened is described.
const CONNECTING: &str = "connect ";

/// What errors say when something other than the server answered: a hotel's sign-in page can't show
/// the server's certificate. Nothing is asked of a server before its certificate is checked.
const IMPOSTOR: &str = "invalid peer certificate";

/// What errors say when a web server answered that its turn to answer more has not come (429).
const TOO_BUSY: &str = "HTTP 429";

/// What errors say, in lowercase, when an open connection goes away, or when a web server lost the
/// mail server behind it.
const LOST: [&str; 13] = [
    "stopped responding",
    "closed the connection",
    "unexpected eof",
    "connection reset",
    "connection aborted",
    "broken pipe",
    "timed out",
    "network is down",
    "network is unreachable",
    "no route to host",
    "http 502",
    "http 503",
    "http 504",
];

impl Reach {
    /// How far the request that failed with `error` got.
    pub fn of(error: &anyhow::Error) -> Self {
        let causes: Vec<String> = error.chain().map(ToString::to_string).collect();
        let nothing_done = |cause: &String| {
            cause.starts_with(CONNECTING) || cause.contains(IMPOSTOR) || cause.contains(TOO_BUSY)
        };
        if causes.iter().any(nothing_done) {
            return Self::Unreached;
        }
        let lost = causes.iter().any(|cause| {
            let cause = cause.to_lowercase();
            LOST.iter().any(|words| cause.contains(words))
        });
        if lost { Self::Lost } else { Self::Refused }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::{fs, thread};

    use anyhow::anyhow;
    use rstest::rstest;
    use tempfile::TempDir;

    use super::*;
    use crate::mail::MailClient;

    /// How far listing the mailboxes of an IMAP account at `server` gets.
    fn listing(server: &str) -> Reach {
        let dir = TempDir::new().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        let account = format!(
            "[accounts.test]\ndefault = true\nemail = \"rae@x.test\"\nimap.server = \"imap://{server}\"\n\
             imap.sasl.plain.username = \"rae\"\nimap.sasl.plain.password.raw = \"pass\"\n"
        );
        fs::write(&config, account).expect("written");
        let error = MailClient::new(vec![config], None)
            .list_mailboxes()
            .expect_err("no server");
        Reach::of(&error)
    }

    #[test]
    fn a_server_that_is_not_there_was_not_reached() {
        let gone = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = gone.local_addr().expect("its address").to_string();
        drop(gone);

        assert_eq!(listing(&address), Reach::Unreached);
    }

    #[test]
    fn a_server_that_hangs_up_was_lost() {
        let server = TcpListener::bind("127.0.0.1:0").expect("a port");
        let address = server.local_addr().expect("its address").to_string();
        thread::spawn(move || drop(server.accept()));

        assert_eq!(listing(&address), Reach::Lost);
    }

    #[rstest]
    #[case::refused("mailbox `Work` does not exist", Reach::Refused)]
    #[case::signed_out("authentication failed", Reach::Refused)]
    #[case::reset("Connection reset by peer (os error 54)", Reach::Lost)]
    #[case::silent("stream stopped responding after 60s", Reach::Lost)]
    #[case::not_the_server("invalid peer certificate: UnknownIssuer", Reach::Unreached)]
    #[case::too_many_requests("JMAP send failed: HTTP 429", Reach::Unreached)]
    #[case::gateway("JMAP send failed: HTTP 503", Reach::Lost)]
    #[case::signed_out_of_a_web_server("JMAP send failed: HTTP 401", Reach::Refused)]
    #[case::ended("Reached unexpected EOF on SMTP stream", Reach::Lost)]
    fn the_words_of_an_error_tell(#[case] text: &str, #[case] reach: Reach) {
        assert_eq!(Reach::of(&anyhow!("{text}").context("move")), reach);
    }
}
