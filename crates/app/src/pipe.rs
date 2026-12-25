//! A private line between the running program and its own `--mcp` part: one question and one answer, a line of JSON each.
//! A named pipe of Windows: no web page and no other PC can reach it. The master copy is `E:\projects\apps\mcp\pipe.rs`.
use serde_json::{Value, json};
use std::{fs::{File, OpenOptions}, io::{BufRead, BufReader, Read, Write}, os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle}}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE}, Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION}, System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT}};

const MOST: u64 = 4 << 20;

/// Each user has their own; so has each test, by its data folder.
fn name(app: &str, test: &str) -> String {
    let mine = std::env::var_os(test).map(|d| d.to_string_lossy().bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)));
    let user = std::env::var("USERNAME").unwrap_or_default();
    format!(r"\\.\pipe\{app}-{user}{}", mine.map_or(String::new(), |h| format!("-{h:x}")))
}

/// Answers questions as long as the program runs. `test` is the variable that names a test's data folder.
pub fn serve(app: &str, test: &str, answer: impl Fn(&Value) -> Result<Value, String> + Send + Sync + Clone + 'static) {
    let wide: Vec<u16> = std::ffi::OsStr::new(&name(app, test)).encode_wide().chain([0]).collect();
    std::thread::spawn(move || {
        let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
        loop {
            // Without rules of its own a pipe lets only this user, administrators and Windows write to it.
            let h = unsafe { CreateNamedPipeW(wide.as_ptr(), PIPE_ACCESS_DUPLEX | first, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS, PIPE_UNLIMITED_INSTANCES, 65536, 65536, 0, std::ptr::null()) };
            if h == INVALID_HANDLE_VALUE {
                return; // somebody else has the name: agents are told that the program does not answer
            }
            first = 0;
            let f = unsafe { File::from_raw_handle(h as _) };
            if unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
                continue;
            }
            let answer = answer.clone();
            std::thread::spawn(move || {
                let mut line = String::new();
                let q = BufReader::new((&f).take(MOST)).read_line(&mut line).ok().and_then(|_| serde_json::from_str::<Value>(&line).ok());
                if let Some(q) = q {
                    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| answer(&q))).unwrap_or(Err("broken".into()));
                    let v = match r { Ok(v) => json!({"ok": v}), Err(e) => json!({"error": e}) };
                    let _ = writeln!(&f, "{v}").and_then(|_| f.sync_all()); // waits until it was read
                }
                unsafe { DisconnectNamedPipe(f.as_raw_handle() as _) };
            });
        }
    });
}

/// None: the program does not run, or is a version without this line.
pub fn ask(app: &str, test: &str, question: &Value) -> Option<Result<Value, String>> {
    let (name, end) = (name(app, test), Instant::now() + Duration::from_secs(3));
    let mut f = loop {
        match OpenOptions::new().read(true).write(true).security_qos_flags(SECURITY_IDENTIFICATION).open(&name) {
            Ok(f) => break f,
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32) && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => return None,
        }
    };
    let mut line = String::new();
    writeln!(f, "{question}").ok()?;
    BufReader::new(f).read_line(&mut line).ok()?;
    let mut v: Value = serde_json::from_str(&line).unwrap_or(json!({"error": "The program ended before it answered."}));
    Some(match v["error"].as_str() {
        Some(e) => Err(e.into()),
        None => Ok(v["ok"].take()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn question_and_answer() {
        assert!(ask("Nobody-here", "NO_SUCH_TEST", &json!({})).is_none());
        let app = format!("Pipe-test-{}", std::process::id());
        serve(&app, "NO_SUCH_TEST", |q| if q["op"] == "bad" { panic!("x") } else if q["op"] == "no" { Err("no".into()) } else { Ok(json!({"got": q["x"], "long": "μ".repeat(200_000)})) });
        std::thread::sleep(Duration::from_millis(100));
        std::thread::scope(|s| (0..12).for_each(|i| drop(s.spawn({ let app = &app; move || {
            let v = ask(app, "NO_SUCH_TEST", &json!({"x": i})).unwrap().unwrap();
            assert_eq!((&v["got"], v["long"].as_str().unwrap().chars().count()), (&json!(i), 200_000));
        }}))));
        assert_eq!(ask(&app, "NO_SUCH_TEST", &json!({"op": "no"})), Some(Err("no".into())));
        assert_eq!(ask(&app, "NO_SUCH_TEST", &json!({"op": "bad"})), Some(Err("broken".into())));
    }
}
