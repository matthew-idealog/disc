//! A local HTTP server that can hold back or cut off a track part-way.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{mpsc, Arc, Mutex};

pub enum Delivery {
    Whole,
    /// Sends this many bytes, then the rest once the channel gets a message.
    HoldAfter(usize, mpsc::Receiver<()>),
    /// Sends this many bytes, then drops the connection.
    CutAfter(usize),
    NotFound,
}

/// Serves `body` to every request and returns its URL.
pub fn serve(body: Vec<u8>, delivery: Delivery) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/track", listener.local_addr().unwrap());
    let shared = Arc::new((body, Mutex::new(delivery)));
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let shared = Arc::clone(&shared);
            // Write errors only mean the engine hung up, which some tests intend.
            std::thread::spawn(move || respond(stream, &shared.0, &shared.1.lock().unwrap()));
        }
    });
    url
}

fn respond(mut stream: TcpStream, body: &[u8], delivery: &Delivery) -> std::io::Result<()> {
    let mut request = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    while request.read_line(&mut line)? > 2 {
        line.clear();
    }
    let status = if matches!(delivery, Delivery::NotFound) { "404 Not Found" } else { "200 OK" };
    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())?;
    match delivery {
        Delivery::Whole | Delivery::NotFound => stream.write_all(body),
        Delivery::CutAfter(bytes) => stream.write_all(&body[..*bytes]),
        Delivery::HoldAfter(bytes, release) => {
            stream.write_all(&body[..*bytes])?;
            let _ = release.recv();
            stream.write_all(&body[*bytes..])
        }
    }
}
