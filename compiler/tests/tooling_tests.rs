//! Phase 6 tooling, through the `huco` command: a web service written in HUCO
//! answering real HTTP requests (interpreted and native), `huco format --check`,
//! and the package commands.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

fn huco() -> Command {
    Command::new(env!("CARGO_BIN_EXE_huco"))
}

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// Starts the to-do service for `requests` requests on a free port; gives it and its port.
fn start_service(native: bool, requests: usize) -> (Child, u16) {
    let mut command = huco();
    command.arg("run");
    if native {
        command.arg("--native");
    }
    let mut child = command
        .args(["main.huco", "0", &requests.to_string()])
        .current_dir(repo().join("examples/todo-service"))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the service starts");
    let stdout = child.stdout.take().expect("stdout");
    let mut line = String::new();
    BufReader::new(stdout).read_line(&mut line).expect("the service says where it listens");
    let port = line.trim().rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or_else(|| panic!("no port in {line:?}"));
    (child, port)
}

/// Sends one request; gives the status code and the body.
fn send(port: u16, method: &str, target: &str, body: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connects");
    write!(stream, "{method} {target} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n{body}", body.len()).expect("sends");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("reads the answer");
    let status = answer.get(9..12).and_then(|s| s.parse().ok()).unwrap_or(0);
    let body = answer.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
    (status, body)
}

fn service_works(native: bool) {
    let (child, port) = start_service(native, 6);
    assert_eq!(send(port, "POST", "/todos", r#"{"title": " Buy milk "}"#), (200, r#"{"id":1,"title":"Buy milk","done":false}"#.into()));
    assert_eq!(send(port, "POST", "/todos/done?id=1", ""), (200, r#"{"id":1,"title":"Buy milk","done":true}"#.into()));
    assert_eq!(send(port, "POST", "/todos/done?id=9", ""), (404, "There is no to-do 9.".into()));
    assert_eq!(send(port, "POST", "/todos", r#"{"title": ""}"#), (400, "A to-do needs a title.".into()));
    assert_eq!(send(port, "DELETE", "/todos", "").0, 404);
    assert_eq!(send(port, "GET", "/todos", ""), (200, r#"[{"id":1,"title":"Buy milk","done":true}]"#.into()));
    let output = child.wait_with_output().expect("the service ends");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn the_web_service_example_answers_requests() {
    service_works(false);
}

#[test]
fn the_web_service_example_answers_requests_natively() {
    service_works(true);
}

#[test]
fn every_huco_file_in_the_repository_is_formatted() {
    let output = huco()
        .args(["format", "--check", "spec/examples", "examples", "benchmarks", "compiler/src/stdlib"])
        .current_dir(repo())
        .output()
        .expect("huco format runs");
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("huco-tooling-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}

fn run_in(dir: &Path, args: &[&str]) -> (bool, String) {
    let output = huco().args(args).current_dir(dir).output().expect("huco runs");
    (output.status.success(), format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr)))
}

#[test]
fn a_new_project_uses_a_path_package() {
    let dir = scratch("packages");
    assert!(run_in(&dir, &["new", "app"]).0);
    let shapes = dir.join("shapes");
    std::fs::create_dir_all(&shapes).expect("package folder");
    std::fs::write(shapes.join("shapes.huco"), "to find area of square side (Integer), giving Integer:\n    return side * side\n").expect("package file");
    let app = dir.join("app");
    let (added, said) = run_in(&app, &["add", "shapes", "--path", "../shapes"]);
    assert!(added, "{said}");
    std::fs::write(app.join("main.huco"), "use shapes\nsay area of square 7\n").expect("main");
    assert_eq!(run_in(&app, &["run", "main.huco"]), (true, "49\n".to_string()));
    let (failed, said) = run_in(&app, &["add", "Bad Name", "--path", "x"]);
    assert!(!failed, "{said}");
    let _ = std::fs::remove_dir_all(&dir);
}
