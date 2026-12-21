//! Web servers. Each listens on a thread of its own and reads every connection's
//! request on a thread of its own, so a slow or silent client holds up nobody
//! else; finished requests wait in a queue for the program's `next request to`.
//!
//! A request the program has taken is kept, by number, until it is replied to.
//! One left without a reply for two minutes is closed, and when too many are
//! waiting, new requests are answered `503 Service Unavailable`.

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use super::http::{read_request, respond, Deadline, Parts, REQUEST_TIME};

/// Connections being read at once, per server; more are closed at once.
const MAX_READING: usize = 256;
/// Finished requests waiting for the program, per server.
const QUEUE: usize = 64;
/// Requests taken by the program and not yet replied to.
const MAX_OPEN: usize = 1024;
/// How long a taken request may wait for its reply.
const REPLY_TIME: Duration = Duration::from_secs(120);

struct Incoming {
    parts: Parts,
    stream: TcpStream,
}

struct Open {
    stream: TcpStream,
    since: Instant,
}

#[derive(Default)]
struct Servers {
    queues: Mutex<HashMap<i64, Arc<Mutex<Receiver<Incoming>>>>>,
    open: Mutex<HashMap<i64, Open>>,
    next: AtomicI64,
}

fn servers() -> &'static Servers {
    static SERVERS: OnceLock<Servers> = OnceLock::new();
    SERVERS.get_or_init(Servers::default)
}

const BROKEN: &str = "The web server stopped working.";

/// Starts a server on `host` and `port` (0: any free port). Gives its number and port.
pub(super) fn start(host: &str, port: u16) -> Result<(i64, u16), String> {
    let listener = TcpListener::bind((host, port)).map_err(|e| format!("Port {port} could not be opened: {e}."))?;
    let actual = listener.local_addr().map(|a| a.port()).unwrap_or(port);
    let (sender, receiver) = sync_channel(QUEUE);
    std::thread::Builder::new().name(format!("huco web server {actual}")).spawn(move || listen(&listener, &sender)).map_err(|e| e.to_string())?;
    let id = servers().next.fetch_add(1, Ordering::Relaxed) + 1;
    servers().queues.lock().map_err(|_| BROKEN)?.insert(id, Arc::new(Mutex::new(receiver)));
    Ok((id, actual))
}

fn listen(listener: &TcpListener, sender: &SyncSender<Incoming>) {
    let reading = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if reading.load(Ordering::Acquire) >= MAX_READING {
            continue; // dropping the connection closes it
        }
        reading.fetch_add(1, Ordering::AcqRel);
        let (sender, counter) = (sender.clone(), Arc::clone(&reading));
        let spawned = std::thread::Builder::new().spawn(move || {
            read_one(stream, &sender);
            counter.fetch_sub(1, Ordering::AcqRel);
        });
        if spawned.is_err() {
            reading.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

/// Reads one connection's request and queues it; a bad request gets `400` here.
fn read_one(mut stream: TcpStream, sender: &SyncSender<Incoming>) {
    let read = read_request(Deadline { stream: &stream, until: Instant::now() + REQUEST_TIME });
    match read {
        Ok(parts) => {
            let _ = sender.send(Incoming { parts, stream });
        }
        Err(problem) => {
            let _ = respond(&mut stream, 400, "text/plain; charset=utf-8", &problem);
        }
    }
}

/// Waits for the next request to server `id`; gives it and its connection's number.
pub(super) fn next(id: i64) -> Result<(Parts, i64), String> {
    let queue = servers().queues.lock().map_err(|_| BROKEN)?.get(&id).cloned().ok_or("This web server is not running.")?;
    let queue = queue.lock().map_err(|_| BROKEN)?;
    loop {
        let Incoming { parts, mut stream } = queue.recv().map_err(|_| BROKEN)?;
        let mut open = servers().open.lock().map_err(|_| BROKEN)?;
        open.retain(|_, o| o.since.elapsed() < REPLY_TIME);
        if open.len() >= MAX_OPEN {
            drop(open);
            let _ = respond(&mut stream, 503, "text/plain; charset=utf-8", "The server is busy; try again soon.");
            continue;
        }
        let connection = servers().next.fetch_add(1, Ordering::Relaxed) + 1;
        open.insert(connection, Open { stream, since: Instant::now() });
        return Ok((parts, connection));
    }
}

/// Replies to request `connection` and closes it.
pub(super) fn reply(connection: i64, status: i64, kind: &str, body: &str) -> Result<(), String> {
    let open = servers().open.lock().map_err(|_| BROKEN)?.remove(&connection);
    let mut open = open.ok_or("This request has already been replied to, or waited more than two minutes for its reply.")?;
    // The client may have gone; that is no failure of the program.
    let _ = respond(&mut open.stream, status, kind, body);
    Ok(())
}
