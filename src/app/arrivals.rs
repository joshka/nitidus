//! Telling the user about new mail while they are in another window.

use super::App;
use super::triage::plural;
use crate::mail::{Envelope, Keyword};
use crate::{system, terminal};

/// Whether the terminal is the window in front, as it last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attention {
    /// It is, or it never said.
    Here,

    /// Another window is.
    Away,
}

impl App {
    /// Announces unread messages just arrived that no rule takes care of, unless the user is
    /// looking.
    pub(super) fn announce(&mut self, mailbox: &str, arrived: &[Envelope]) {
        if self.attention == Attention::Here || !self.settings.notify.new_mail {
            return;
        }
        let news: Vec<&Envelope> = arrived
            .iter()
            .filter(|envelope| !envelope.has(Keyword::Seen) && !self.is_filed(mailbox, envelope))
            .collect();
        let Some((title, body)) = announcement(&news) else {
            return;
        };
        match &self.settings.notify.command {
            Some(command) => {
                if let Err(error) = system::notify(command, &title, &body) {
                    self.error(format!("{error:#}"));
                }
            }
            None => terminal::notify(&format!("{title}: {body}")),
        }
    }
}

/// The title and text announcing `news`: one message by its sender and subject, several by how
/// many and who from.
fn announcement(news: &[&Envelope]) -> Option<(String, String)> {
    let (first, rest) = news.split_first()?;
    if rest.is_empty() {
        let subject = first.subject_or_placeholder().to_owned();
        return Some((first.sender().to_owned(), subject));
    }
    let mut senders: Vec<&str> = Vec::new();
    for envelope in news {
        if !senders.contains(&envelope.sender()) {
            senders.push(envelope.sender());
        }
    }
    let title = format!("{} new message{}", news.len(), plural(news.len()));
    Some((title, senders.join(", ")))
}

#[cfg(test)]
mod tests {
    use rstest::rstest;

    use super::*;
    use crate::mail::fixtures::envelope;

    #[rstest]
    #[case::none(&[], None)]
    #[case::one(&[("Ada", "Engine")], Some(("Ada", "Engine")))]
    #[case::several(&[("Ada", "Engine"), ("Rae", "Hi"), ("Ada", "Loop")], Some(("3 new messages", "Ada, Rae")))]
    fn new_mail_is_announced_briefly(
        #[case] mail: &[(&str, &str)],
        #[case] said: Option<(&str, &str)>,
    ) {
        let news: Vec<Envelope> = mail
            .iter()
            .map(|(from, subject)| envelope("1", from, subject, 1, &[]))
            .collect();

        let announced = announcement(&news.iter().collect::<Vec<_>>());

        let said = said.map(|(title, body)| (title.to_owned(), body.to_owned()));
        assert_eq!(announced, said);
    }
}
