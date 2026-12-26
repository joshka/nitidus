//! What a JMAP account does differently: its connection is a web server's, which closes it when it
//! has not been used for a while.

use serde_json::{Value, json};

use super::jmap_server::{JmapServer, Keeps};
use super::{FlagChange, Labeling, MailClient, Mailbox, Placed, Reach, Selection};

/// An account with an inbox and an archive.
fn mail(method: &str, arguments: &Value) -> Value {
    match method {
        "Mailbox/get" => json!({
            "accountId": "A", "state": "1", "notFound": [],
            "list": [mailbox("I", "Inbox", "inbox"), mailbox("R", "Archive", "archive")],
        }),
        "Email/get" => emails(&arguments["ids"]),
        "Email/set" => json!({
            "accountId": "A", "oldState": "1", "newState": "2",
            "updated": arguments["update"].as_object().map(|update| {
                update.keys().map(|id| (id.clone(), Value::Null)).collect::<serde_json::Map<_, _>>()
            }),
        }),
        _ => json!({}),
    }
}

/// The answer about the messages with these ids.
fn emails(ids: &Value) -> Value {
    let all = [
        json!({"id": "moved", "messageId": ["lunch@x.test"], "mailboxIds": {"R": true}}),
        json!({"id": "stayed", "messageId": ["tea@x.test"], "mailboxIds": {"I": true}}),
        json!({"id": "other", "messageId": ["news@x.test"], "mailboxIds": {"R": true}}),
    ];
    let ids: Vec<&Value> = ids.as_array().into_iter().flatten().collect();
    let known = |id: &Value| all.iter().any(|email| email["id"] == *id);
    let gone: Vec<&Value> = ids.iter().copied().filter(|id| !known(id)).collect();
    let found: Vec<&Value> = all
        .iter()
        .filter(|email| ids.contains(&&email["id"]))
        .collect();
    json!({"accountId": "A", "state": "1", "notFound": gone, "list": found})
}

/// The answer about one mailbox.
fn mailbox(id: &str, name: &str, role: &str) -> Value {
    json!({
        "id": id, "name": name, "role": role, "sortOrder": 1, "isSubscribed": true,
        "totalEmails": 1, "unreadEmails": 0, "totalThreads": 1, "unreadThreads": 0,
        "myRights": {
            "mayReadItems": true, "mayAddItems": true, "mayRemoveItems": true,
            "maySetSeen": true, "maySetKeywords": true, "mayCreateChild": true,
            "mayRename": true, "mayDelete": true, "maySubmit": true,
        },
    })
}

/// The names of the mailboxes `client` lists.
fn names(client: &mut MailClient) -> Vec<String> {
    let mailboxes: Vec<Mailbox> = client.list_mailboxes().expect("the mailboxes");
    mailboxes.into_iter().map(|mailbox| mailbox.name).collect()
}

#[test]
fn a_read_goes_on_when_the_server_has_closed_the_connection() {
    let server = JmapServer::start(Keeps::Answers(2), mail);
    let mut client = server.client().for_reading();
    let first = names(&mut client);

    let second = names(&mut client);

    assert_eq!((first, server.called("Mailbox/get")), (second, 2));
}

#[test]
fn a_kept_connection_is_used_again() {
    let server = JmapServer::start(Keeps::Open, mail);
    let mut client = server.client();
    let first = names(&mut client);

    assert_eq!(first, names(&mut client));
}

#[test]
fn a_server_that_hangs_up_was_lost_and_one_that_is_gone_not_reached() {
    let server = JmapServer::start(Keeps::Answers(0), mail);
    let hung_up = server.client().list_mailboxes().expect_err("no answer");
    let (_dir, mut gone) = JmapServer::gone();
    let gone = gone.list_mailboxes().expect_err("no server");

    assert_eq!(
        (Reach::of(&hung_up), Reach::of(&gone)),
        (Reach::Lost, Reach::Unreached)
    );
}

#[test]
fn a_moved_message_is_found_by_the_id_it_had_only_where_it_is_now() {
    let server = JmapServer::start(Keeps::Open, mail);
    let mut client = server.client();
    let wanted = ["lunch@x.test", "tea@x.test"].map(str::to_owned);
    let once = ["moved", "stayed", "other", "gone"].map(str::to_owned);

    let found = client.find_messages("R", &wanted, &once).expect("a search");

    assert_eq!(found, ["moved"]);
}

#[test]
fn a_message_whose_id_was_never_known_is_not_found() {
    let server = JmapServer::start(Keeps::Open, mail);
    let wanted = ["lunch@x.test".to_owned()];

    let found = server.client().find_messages("R", &wanted, &[]);

    assert_eq!(found.expect("a search"), Vec::<String>::new());
}

#[test]
fn a_message_is_looked_up_again_when_the_server_has_closed_that_connection() {
    let server = JmapServer::start(Keeps::Answers(2), mail);
    let mut client = server.client().for_reading();
    let wanted = ["lunch@x.test".to_owned()];
    let once = ["moved".to_owned()];
    let first = client.find_messages("R", &wanted, &once).expect("a search");

    let second = client.find_messages("R", &wanted, &once);

    assert_eq!(second.expect("a search"), first);
}

#[test]
fn a_message_is_labeled_by_the_mailboxes_it_is_in() {
    let server = JmapServer::start(Keeps::Open, mail);
    let mut client = server.client();
    let ids = vec!["moved".to_owned()];

    let placed = client.read_labels(&ids).expect("its labels");
    let labeled = client.label(&Labeling {
        selection: Selection {
            mailbox: "I".into(),
            ids: ids.clone(),
        },
        change: FlagChange::Add,
    });

    let expected = Placed {
        id: "moved".into(),
        mailboxes: vec!["R".into()],
    };
    assert_eq!(placed, [expected]);
    labeled.expect("labeled");
    assert_eq!(server.called("Email/set"), 1);
}
