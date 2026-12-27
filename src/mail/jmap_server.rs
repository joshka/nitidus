//! A JMAP server for tests, on localhost: it answers each method as it is told and notes every
//! call.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use serde_json::{Value, json};
use tempfile::TempDir;

use super::MailClient;

/// How long the server keeps a connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keeps {
    /// Until the client closes it.
    Open,

    /// For this many answers, then it closes it without having said so, as when it sat unused.
    Answers(usize),
}

/// A running server.
pub struct JmapServer {
    /// Holds the config of an account on it.
    dir: TempDir,

    /// The names of the methods called.
    calls: Arc<Mutex<Vec<String>>>,
}

impl JmapServer {
    /// Starts one that answers a method call, its name and arguments, with what `answer` makes.
    pub fn start(keeps: Keeps, answer: fn(&str, &Value) -> Value) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let dir = TempDir::new().expect("a temporary directory");
        std::fs::write(dir.path().join("config.toml"), account(&url)).expect("written");
        let calls = Arc::<Mutex<Vec<String>>>::default();
        let noted = Arc::clone(&calls);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (url, noted) = (url.clone(), Arc::clone(&noted));
                thread::spawn(move || converse(&stream, keeps, &url, &noted, answer));
            }
        });
        Self { dir, calls }
    }

    /// A client of an account whose server is no longer there.
    pub fn gone() -> (TempDir, MailClient) {
        let port = TcpListener::bind("127.0.0.1:0").expect("a port");
        let url = format!("http://{}", port.local_addr().expect("its address"));
        drop(port);
        let dir = TempDir::new().expect("a temporary directory");
        let config = dir.path().join("config.toml");
        std::fs::write(&config, account(&url)).expect("written");
        (dir, MailClient::new(vec![config], None))
    }

    /// A client of the account on it.
    pub fn client(&self) -> MailClient {
        MailClient::new(vec![self.dir.path().join("config.toml")], None)
    }

    /// The account on it as a config file has it.
    pub fn config(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("config.toml")).expect("the config")
    }

    /// How often `method` was called.
    pub fn called(&self, method: &str) -> usize {
        let calls = self.calls.lock().unwrap_or_else(PoisonError::into_inner);
        calls.iter().filter(|call| *call == method).count()
    }
}

/// The config of an account on the server at `url`.
fn account(url: &str) -> String {
    format!(
        "[accounts.test]\ndefault = true\nemail = \"rae@x.test\"\n\
         jmap.server = \"{url}/session\"\njmap.auth.bearer.token.raw = \"token\"\n"
    )
}

/// Answers the requests of one connection.
fn converse(
    stream: &TcpStream,
    keeps: Keeps,
    url: &str,
    calls: &Mutex<Vec<String>>,
    answer: fn(&str, &Value) -> Value,
) {
    let mut reader = BufReader::new(stream);
    let mut answered = 0;
    while keeps != Keeps::Answers(answered) {
        let Some((target, body)) = request(&mut reader) else {
            return;
        };
        if target.starts_with("/events") {
            push(stream);
            return;
        }
        let reply = match serde_json::from_slice::<Value>(&body) {
            _ if target.starts_with("/upload") => {
                json!({"accountId": "A", "blobId": "B", "type": "message/rfc822", "size": 1})
            }
            Ok(request) => responses(&request, calls, answer),
            Err(_) => session(url),
        };
        let reply = reply.to_string();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", reply.len());
        let mut stream = stream;
        if write!(stream, "{head}{reply}").is_err() {
            return;
        }
        answered += 1;
    }
}

/// Pushes a keep-alive and one change, then hangs up.
fn push(mut stream: &TcpStream) {
    let events = [
        "event: ping\ndata: {\"interval\":60}\n\n",
        "event: state\ndata: {\"@type\":\"StateChange\",\"changed\":{\"A\":{\"Email\":\"2\"}}}\n\n",
    ];
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked";
    write!(stream, "{head}\r\n\r\n").expect("the head");
    for event in events {
        write!(stream, "{:x}\r\n{event}\r\n", event.len()).expect("an event");
    }
}

/// Where the next request goes and its body, empty for a `GET`, or `None` once the client hung up.
fn request(reader: &mut BufReader<&TcpStream>) -> Option<(String, Vec<u8>)> {
    let mut length = 0;
    let mut first = String::new();
    reader.read_line(&mut first).ok()?;
    let target = first.split(' ').nth(1)?.to_owned();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let line = line.trim().to_lowercase();
        if let Some(value) = line.strip_prefix("content-length:") {
            length = value.trim().parse().ok()?;
        }
        if line.is_empty() {
            break;
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).ok()?;
    Some((target, body))
}

/// The answers to every method call of `request`.
fn responses(
    request: &Value,
    calls: &Mutex<Vec<String>>,
    answer: fn(&str, &Value) -> Value,
) -> Value {
    let methods = request["methodCalls"].as_array().cloned();
    let answers = methods.unwrap_or_default().into_iter().map(|call| {
        let method = call[0].as_str().unwrap_or_default();
        calls
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(method.to_owned());
        json!([method, answer(method, &call[1]), call[2]])
    });
    json!({ "methodResponses": answers.collect::<Vec<_>>(), "sessionState": "s" })
}

/// The session: where things are and what the server can do.
fn session(url: &str) -> Value {
    let mail = "urn:ietf:params:jmap:mail";
    let contacts = "urn:ietf:params:jmap:contacts";
    let masked = "https://www.fastmail.com/dev/maskedemail";
    let submission = "urn:ietf:params:jmap:submission";
    json!({
        "username": "rae",
        "accounts": { "A": {
            "name": "rae", "isPersonal": true, "isReadOnly": false, "accountCapabilities": {
                mail: {}, submission: { "maxDelayedSend": 86400 },
            },
        } },
        "primaryAccounts": { mail: "A", submission: "A", masked: "A", contacts: "A" },
        "capabilities": { "urn:ietf:params:jmap:core": {}, mail: {}, submission: {} },
        "apiUrl": format!("{url}/api"),
        "downloadUrl": format!("{url}/download/{{accountId}}/{{blobId}}/{{name}}?type={{type}}"),
        "uploadUrl": format!("{url}/upload/{{accountId}}"),
        "eventSourceUrl": format!("{url}/events"),
        "state": "s",
    })
}
