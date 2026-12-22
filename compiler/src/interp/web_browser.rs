//! The `web` module's phrases in a browser, where a program can't serve or fetch
//! pages itself: each fails with a message that says so (the program still checks).

use super::value::Value;

const NAMES: [&str; 9] = [
    "web server on port _",
    "public web server on port _",
    "next request to _",
    "reply to _ with _",
    "reply to _ with status _ and _",
    "reply to _ with json of _",
    "reply to _ with page _",
    "contents of url _",
    "response to posting _ to url _",
];

pub(crate) fn phrases(name: &str, _: &[Value]) -> Option<Result<Value, String>> {
    NAMES.contains(&name).then(|| Err("The `web` module doesn't work in the browser. Download HUCO to use it.".into()))
}
