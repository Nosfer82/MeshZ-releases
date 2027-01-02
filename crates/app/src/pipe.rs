//! A private line between the running program and its own `--mcp` part: one question and one answer, a line of JSON each.
//! A named pipe of Windows: no web page and no other PC can reach it. The master copy is `E:\projects\apps\mcp\pipe.rs`.
use serde_json::{Value, json};
use std::{ffi::c_void, fs::{File, OpenOptions}, io::{BufRead, BufReader, Read, Write}, os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::{AsRawHandle, FromRawHandle}}, ptr::{null, null_mut}, sync::{Arc, atomic::{AtomicUsize, Ordering}}, time::{Duration, Instant}};
use windows_sys::Win32::{Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError, INVALID_HANDLE_VALUE}, Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_DUPLEX, SECURITY_IDENTIFICATION}, System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT}};

const MOST: u64 = 4 << 20;
const MAX_INSTANCES: u32 = 16;

#[repr(C)]
struct SecurityAttributes {
    n_length: u32,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: i32,
}
#[repr(C)]
struct TokenUser {
    sid: *mut c_void,
    attributes: u32,
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentProcess() -> *mut c_void;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
    fn CloseHandle(h: *mut c_void) -> i32;
    fn LocalFree(mem: *mut c_void) -> *mut c_void;
    fn GetNamedPipeServerProcessId(pipe: *mut c_void, pid: *mut u32) -> i32;
}
#[link(name = "advapi32")]
unsafe extern "system" {
    fn OpenProcessToken(proc: *mut c_void, access: u32, token: *mut *mut c_void) -> i32;
    fn GetTokenInformation(token: *mut c_void, class: u32, info: *mut c_void, len: u32, out_len: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, string_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl: *const u16, rev: u32, sd: *mut *mut c_void, size: *mut u32) -> i32;
}

fn wide(s: &str) -> Vec<u16> {
    std::ffi::OsStr::new(s).encode_wide().chain([0]).collect()
}
fn process_sid(proc: *mut c_void) -> Option<String> {
    const TOKEN_QUERY: u32 = 0x0008;
    const TOKEN_USER_CLASS: u32 = 1;
    unsafe {
        let mut tok = null_mut();
        if OpenProcessToken(proc, TOKEN_QUERY, &mut tok) == 0 || tok.is_null() {
            return None;
        }
        let mut need = 0u32;
        GetTokenInformation(tok, TOKEN_USER_CLASS, null_mut(), 0, &mut need);
        let mut out = None;
        if need >= std::mem::size_of::<TokenUser>() as u32 && need <= 4096 {
            let mut buf = vec![0u64; (need as usize).div_ceil(8)];
            if GetTokenInformation(tok, TOKEN_USER_CLASS, buf.as_mut_ptr().cast(), need, &mut need) != 0 {
                let tu = &*(buf.as_ptr() as *const TokenUser);
                let mut s: *mut u16 = null_mut();
                if !tu.sid.is_null() && ConvertSidToStringSidW(tu.sid, &mut s) != 0 && !s.is_null() {
                    let mut len = 0usize;
                    while *s.add(len) != 0 {
                        len += 1;
                    }
                    out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(s, len)));
                    LocalFree(s.cast());
                }
            }
        }
        CloseHandle(tok);
        out
    }
}
fn my_sid() -> Option<String> {
    unsafe { process_sid(GetCurrentProcess()) }
}
fn fnv(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3))
}

/// Each user has their own, keyed by SID (not spoofable USERNAME); so has each test, by its data folder.
fn name(app: &str, test: &str) -> String {
    let mine = std::env::var_os(test).map(|d| format!("-{:x}", fnv(&d.to_string_lossy()))).unwrap_or_default();
    let who = my_sid().map(|s| format!("{:016x}", fnv(&s))).unwrap_or_else(|| std::env::var("USERNAME").unwrap_or_default());
    format!(r"\\.\pipe\{app}-{who}{mine}")
}

/// Answers questions as long as the program runs. `test` is the variable that names a test's data folder.
pub fn serve(app: &str, test: &str, answer: impl Fn(&Value) -> Result<Value, String> + Send + Sync + Clone + 'static) {
    let pipe_name = wide(&name(app, test));
    let sddl = my_sid().map(|sid| wide(&format!("D:P(A;;GA;;;SY)(A;;GA;;;{sid})")));
    struct Slot(Arc<AtomicUsize>);
    impl Drop for Slot {
        fn drop(&mut self) {
            self.0.fetch_sub(1, Ordering::SeqCst);
        }
    }
    let active = Arc::new(AtomicUsize::new(0));
    std::thread::spawn(move || {
        let mut first = FILE_FLAG_FIRST_PIPE_INSTANCE;
        loop {
            let mut sd = null_mut();
            let sa_ptr = if let Some(ref sddl) = sddl {
                if unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), 1, &mut sd, null_mut()) } == 0 || sd.is_null() {
                    return;
                }
                let sa = SecurityAttributes { n_length: std::mem::size_of::<SecurityAttributes>() as u32, lp_security_descriptor: sd, b_inherit_handle: 0 };
                Some(sa)
            } else {
                None
            };
            let h = unsafe {
                CreateNamedPipeW(
                    pipe_name.as_ptr(),
                    PIPE_ACCESS_DUPLEX | first,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    MAX_INSTANCES,
                    65536,
                    65536,
                    0,
                    sa_ptr.as_ref().map_or(null(), |s| (s as *const SecurityAttributes).cast()),
                )
            };
            if !sd.is_null() {
                unsafe { LocalFree(sd) };
            }
            if h == INVALID_HANDLE_VALUE {
                return; // somebody else has the name: agents are told that the program does not answer
            }
            first = 0;
            let f = unsafe { File::from_raw_handle(h as _) };
            if unsafe { ConnectNamedPipe(h, std::ptr::null_mut()) } == 0 && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED {
                continue;
            }
            if active.load(Ordering::SeqCst) >= MAX_INSTANCES as usize {
                unsafe { DisconnectNamedPipe(f.as_raw_handle() as _) };
                continue;
            }
            active.fetch_add(1, Ordering::SeqCst);
            let slot = Slot(active.clone());
            let answer = answer.clone();
            std::thread::spawn(move || {
                let _slot = slot;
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

fn server_is_me(f: &File) -> bool {
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    let Some(mine) = my_sid() else { return false };
    unsafe {
        let mut pid = 0u32;
        if GetNamedPipeServerProcessId(f.as_raw_handle().cast(), &mut pid) == 0 || pid == 0 {
            return false;
        }
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if proc.is_null() {
            return false;
        }
        let same = process_sid(proc).as_deref() == Some(mine.as_str());
        CloseHandle(proc);
        same
    }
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
    if !server_is_me(&f) {
        return None;
    }
    let mut line = String::new();
    writeln!(f, "{question}").ok()?;
    BufReader::new((&f).take(MOST)).read_line(&mut line).ok()?;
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
