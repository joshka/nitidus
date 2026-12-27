//! A web server on localhost with the images the demo's mail only points to.
//!
//! It counts what it is asked for, so a test can see that reading mail asks for nothing.

use std::collections::HashMap;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{LazyLock, Mutex};
use std::thread;

use anyhow::{Context, Result};

use super::art;

/// How many requests each server of this process has had, by port, as tests may share a process.
static ASKED: LazyLock<Mutex<HashMap<u16, usize>>> = LazyLock::new(Mutex::default);

/// How many requests the server on `port` has had.
#[cfg(test)]
pub fn asked(port: u16) -> usize {
    let asked = ASKED.lock().expect("the counts");
    asked.get(&port).copied().unwrap_or_default()
}

/// Starts the server on a free localhost port, returning the port.
pub fn start() -> Result<u16> {
    let listener = TcpListener::bind("127.0.0.1:0").context("bind the web server")?;
    let address = listener.local_addr();
    let port = address.context("read the web server's port")?.port();
    let logo = art::logo()?;
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            count(port);
            let _hung_up = answer(stream, &logo);
        }
    });
    Ok(port)
}

/// Counts a request to the server on `port`.
fn count(port: u16) {
    if let Ok(mut asked) = ASKED.lock() {
        *asked.entry(port).or_default() += 1;
    }
}

/// Answers one request with `logo`, or with nothing for any other path.
fn answer(mut stream: TcpStream, logo: &[u8]) -> io::Result<()> {
    let lines = BufReader::new(stream.try_clone()?).lines();
    let head: Vec<String> = lines
        .map_while(Result::ok)
        .take_while(|line| !line.is_empty())
        .collect();
    let found = head
        .first()
        .is_some_and(|line| line.contains(" /logo.png "));
    let (status, body) = if found {
        ("200 OK", logo)
    } else {
        ("404 Not Found", &[][..])
    };
    let length = body.len();
    write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: image/png\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    )?;
    stream.write_all(body)
}
