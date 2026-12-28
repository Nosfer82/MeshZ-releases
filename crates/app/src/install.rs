//! Putting MeshZ on a PC and taking it off again, for one user and without administrator rights. Method from Kouti and TorrentZ.
//! Messages, history and backups go only when the person says so.
use crate::settings;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{ffi::{OsStr, OsString}, fs, io, os::windows::{ffi::OsStrExt, process::CommandExt}, path::{Path, PathBuf}, process::Command, ptr::null, sync::atomic::{AtomicBool, Ordering}, time::Duration};
use tauri::{RunEvent, WebviewUrl, WebviewWindowBuilder, window::Color};
use windows_sys::Win32::{System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RRF_RT_REG_SZ, RegDeleteTreeW, RegGetValueW, RegSetKeyValueW}};

const EXE: &str = "MeshZ.exe";
/// Everything that is installed, and so everything that is ever removed. A test compares it with what is packed.
pub const FILES: [&str; 4] = [EXE, "THIRD-PARTY.txt", "LICENSE", "licences\\Rust-crates.txt"];
const FOLDERS: [&str; 1] = ["licences"];
const UNINSTALL: &str = "Microsoft\\Windows\\CurrentVersion\\Uninstall\\MeshZ";

fn testing() -> bool { std::env::var_os("MESHZ_DATA").is_some() }
use crate::greek;
fn wide(s: impl AsRef<OsStr>) -> Vec<u16> { s.as_ref().encode_wide().chain([0]).collect() }
fn exe_folder() -> PathBuf { std::env::current_exe().ok().and_then(|p| Some(p.parent()?.to_path_buf())).unwrap_or_default() }
fn same(a: &Path, b: &Path) -> bool { matches!((fs::canonicalize(a), fs::canonicalize(b)), (Ok(a), Ok(b)) if a == b) }

/// The part of the registry that is written; tests use another one.
struct Reg(String);
impl Reg {
    fn real() -> Self { Reg(if testing() { "Software\\MeshZTest" } else { "Software" }.into()) }
    fn raw(&self, key: &str, name: &str, kind: u32, p: *const std::ffi::c_void, n: usize) -> io::Result<()> {
        let r = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, wide(format!("{}\\{key}", self.0)).as_ptr(), wide(name).as_ptr(), kind, p, n as u32) };
        if r == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(r as i32)) }
    }
    fn set(&self, key: &str, name: &str, v: impl AsRef<OsStr>) -> io::Result<()> { let v = wide(v); self.raw(key, name, REG_SZ, v.as_ptr().cast(), v.len() * 2) }
    fn number(&self, key: &str, name: &str, v: u32) -> io::Result<()> { self.raw(key, name, REG_DWORD, (&raw const v).cast(), 4) }
    fn get(&self, key: &str, name: &str) -> Option<String> {
        let mut b = [0u16; 2048];
        let mut n = size_of_val(&b) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(format!("{}\\{key}", self.0)).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null::<u32>().cast_mut(), b.as_mut_ptr().cast(), &mut n) };
        (r == 0).then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
    }
    fn forget(&self) { unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(format!("{}\\{UNINSTALL}", self.0)).as_ptr()) }; }
    fn installed(&self) -> Option<PathBuf> { self.get(UNINSTALL, "InstallLocation").map(PathBuf::from).filter(|p| p.join(EXE).is_file()) }
    /// The entry in the list of programs in Windows Settings.
    fn listed(&self, dir: &Path) -> io::Result<()> {
        let exe = dir.join(EXE);
        let size: u64 = FILES.iter().filter_map(|f| Some(fs::metadata(dir.join(f)).ok()?.len())).sum();
        for (n, v) in [("DisplayName", "MeshZ".into()), ("DisplayVersion", env!("CARGO_PKG_VERSION").into()), ("Publisher", "Nosfer82".into()), ("DisplayIcon", format!("{},0", exe.display())), ("InstallLocation", dir.display().to_string()), ("UninstallString", format!("\"{}\" --uninstall", exe.display()))] {
            self.set(UNINSTALL, n, v)?;
        }
        self.number(UNINSTALL, "EstimatedSize", (size / 1024) as u32)?;
        self.number(UNINSTALL, "NoModify", 1)?;
        self.number(UNINSTALL, "NoRepair", 1)
    }
}

/// Is this very file running, apart from us?
fn runs(exe: &Path) -> bool { any(exe, |_| true) }
/// The same, but only one with a window. Those that serve agents have none, and may go on with the old file.
fn works(exe: &Path) -> bool {
    use windows_sys::Win32::{Foundation::{HWND, LPARAM}, UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowThreadProcessId}};
    unsafe extern "system" fn look(h: HWND, p: LPARAM) -> i32 {
        unsafe {
            let (want, mut of, mut name) = (&mut *(p as *mut (u32, bool)), 0, [0u16; 64]);
            GetWindowThreadProcessId(h, &mut of);
            let n = GetClassNameW(h, name.as_mut_ptr(), 64).max(0) as usize;
            // Every program made with Tauri has this one, seen by nobody.
            want.1 |= of == want.0 && String::from_utf16_lossy(&name[..n]) == "Tao Thread Event Target";
            !want.1 as i32
        }
    }
    any(exe, |id| {
        let mut want = (id, false);
        unsafe { EnumWindows(Some(look), &raw mut want as LPARAM) };
        want.1
    })
}
fn any(exe: &Path, also: impl Fn(u32) -> bool) -> bool {
    use windows_sys::Win32::{Foundation::{CloseHandle, INVALID_HANDLE_VALUE}, System::{Diagnostics::ToolHelp::*, Threading::{GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW}}};
    let (Ok(want), Some(name)) = (fs::canonicalize(exe), exe.file_name().map(|n| n.to_string_lossy().into_owned())) else { return false };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE { return false }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let (mut more, mut found) = (Process32FirstW(snap, &mut p) != 0, false);
        while more && !found {
            let len = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            if p.th32ProcessID != GetCurrentProcessId() && String::from_utf16_lossy(&p.szExeFile[..len]).eq_ignore_ascii_case(&name) {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, p.th32ProcessID);
                if !h.is_null() {
                    let (mut b, mut n) = (vec![0u16; 32768], 32768u32);
                    found = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut n) != 0 && fs::canonicalize(String::from_utf16_lossy(&b[..n as usize])).is_ok_and(|f| f == want) && also(p.th32ProcessID);
                    CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut p) != 0;
        }
        CloseHandle(snap);
        found
    }
}
/// Nothing is replaced or removed under a program that runs. The person closes it.
fn at_rest(dir: &Path, removes: bool) -> Result<(), String> {
    let exe = dir.join(EXE);
    for _ in 0..if auto() { 100 } else { 0 } { if !works(&exe) { break } std::thread::sleep(Duration::from_millis(200)); }
    if if removes { runs(&exe) } else { works(&exe) } { Err("still_runs".into()) } else { Ok(()) }
}

/// A folder of its own: new, empty, or already MeshZ's. Never a portable copy, whose settings lie beside it.
fn suitable(dir: &Path) -> Result<(), &'static str> {
    if !dir.is_absolute() || dir.parent().is_none() || dir.to_string_lossy().starts_with("\\\\") { return Err("bad_folder") }
    if dir.join("portable").exists() { return Err("folder_portable") }
    match fs::read_dir(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(_) => Err("bad_folder"),
        Ok(mut l) => if l.next().is_none() || dir.join(EXE).is_file() { Ok(()) } else { Err("folder_used") },
    }
}
fn copy_files(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(f) = FILES.iter().find(|f| !from.join(f).is_file()) { return Err(io::Error::new(io::ErrorKind::NotFound, *f)) }
    let all = FILES;
    for d in FOLDERS { fs::create_dir_all(to.join(d))?; }
    // All are there before the first one is replaced.
    let part = |f: &str| to.join(format!("{f}.new"));
    let r = all.iter().try_for_each(|f| fs::copy(from.join(f), part(f)).map(drop)).and_then(|()| all.iter().try_for_each(|f| put(&part(f), &to.join(f))));
    if r.is_err() { all.iter().for_each(|f| drop(fs::remove_file(part(f)))); }
    r
}
/// Puts a file in the place of another. One that an agent still uses cannot be replaced, but Windows lets it step aside;
/// the agent goes on with the old one until it starts again.
fn put(new: &Path, at: &Path) -> io::Result<()> {
    olds(at).for_each(|p| drop(fs::remove_file(p)));
    let Err(e) = fs::rename(new, at) else { return Ok(()) };
    let Some(aside) = olds(at).find(|p| !p.exists()) else { return Err(e) };
    fs::rename(at, &aside)?;
    fs::rename(new, at).inspect_err(|_| drop(fs::rename(&aside, at)))
}
fn olds(at: &Path) -> impl Iterator<Item = PathBuf> + use<> {
    let at = at.as_os_str().to_owned();
    (1..20).map(move |n| [&at, OsStr::new(&format!(".old{n}"))].into_iter().collect::<OsString>().into())
}
/// By name only, so nothing else that lies in the folder is touched; a folder goes only when it is empty.
fn remove_files(dir: &Path) {
    for f in FILES.iter() { olds(&dir.join(f)).chain([dir.join(f)]).for_each(|p| drop(fs::remove_file(p))); }
    for d in FOLDERS { let _ = fs::remove_dir(dir.join(d)); }
    let _ = fs::remove_dir(dir);
}
fn desktop() -> PathBuf {
    use windows::Win32::{System::Com::CoTaskMemFree, UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath}};
    unsafe {
        if let Ok(p) = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None) {
            let s = p.to_string();
            CoTaskMemFree(Some(p.0.cast()));
            if let Ok(s) = s { return s.into() }
        }
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join("Desktop")
}
fn links() -> [PathBuf; 2] {
    if testing() { return ["start.lnk", "desktop.lnk"].map(|n| settings::home().join(n)) }
    [PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("Microsoft\\Windows\\Start Menu\\Programs\\MeshZ.lnk"), desktop().join("MeshZ.lnk")]
}
fn shortcut(exe: &Path, at: &Path) -> windows::core::Result<()> {
    use windows::{Win32::{System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile}, UI::Shell::{IShellLinkW, ShellLink}}, core::{HSTRING, Interface}};
    unsafe {
        let uninit = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = (|| {
            let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
            l.SetPath(&HSTRING::from(exe.as_os_str()))?;
            l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe).as_os_str()))?;
            l.cast::<IPersistFile>()?.Save(&HSTRING::from(at.as_os_str()), true)
        })();
        if uninit { CoUninitialize(); }
        r
    }
}
/// This program itself can only go once it has ended, and its last message may stay open for a while.
fn finish_later(dir: &Path) -> io::Result<()> {
    let names: Vec<_> = FILES.iter().filter(|f| dir.join(f).exists()).collect();
    if names.is_empty() { return Ok(()) }
    // The folder goes in as a variable, so that no character in it means anything to cmd.
    // cmd skips the rest of a line after an "if" that is not true, hence the brackets around each one.
    // Each file is tried until it is gone: a virus scanner may hold one a little longer than the others.
    let del = names.iter().map(|f| format!("(if exist \"{f}\" (ping -n 2 127.0.0.1 >nul & del /f /q \"{f}\"))")).collect::<Vec<_>>().join(" & ");
    let gone = names.iter().map(|f| format!("if not exist \"{f}\"")).collect::<Vec<_>>().join(" ");
    let inner = FOLDERS.map(|d| format!("(if exist \"{d}\" rd \"{d}\")")).join(" & ");
    let line = OsString::from(format!("/d /v:on /c \"cd /d \"!MESHZ_DIR!\" && (for /l %i in (1,1,7200) do @({del} & {gone} ({inner} & cd /d \"%SystemRoot%\" & rd \"!MESHZ_DIR!\" & exit)))\""));
    Command::new(PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\cmd.exe")).raw_arg(line).env("MESHZ_DIR", dir).current_dir(std::env::temp_dir()).creation_flags(0x0800_0000 /* no window */).spawn().map(drop)
}

static REMOVES: AtomicBool = AtomicBool::new(false);
/// Is this the installed copy? A portable one is not touched by an installer.
pub fn here() -> bool { Reg::real().installed().is_some_and(|d| same(&d, &exe_folder())) }
/// Started by the program itself, which is just closing.
fn auto() -> bool { std::env::args().any(|a| a == "--update") }

#[tauri::command(async)]
fn setup_state() -> Value {
    let at = Reg::real().installed();
    json!({
        "removes": REMOVES.load(Ordering::Relaxed),
        "language": if greek() { "el" } else { "en" },
        "version": env!("CARGO_PKG_VERSION"),
        "installed": at,
        "auto": at.is_some() && auto(),
        "folder": at.clone().unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("Programs\\MeshZ")),
        "start_menu": at.is_none() || links()[0].is_file(),
        // The user wants a shortcut from every installer, also when an older install had none.
        "desktop": true,
        "complete": FILES.iter().all(|f| exe_folder().join(f).is_file()),
    })
}
#[derive(Deserialize)]
struct Choice { folder: PathBuf, start_menu: bool, desktop: bool }
#[tauri::command(async)]
fn setup_install(choice: Choice) -> Result<PathBuf, String> {
    let text = |e: io::Error| format!("disk: {e}");
    let dir = std::path::absolute(&choice.folder).map_err(text)?;
    suitable(&dir)?;
    if same(&exe_folder(), &dir) { return Err("bad_folder".into()) }
    let r = Reg::real();
    let before = r.installed();
    for d in before.iter().chain([&dir]) { at_rest(d, false)?; }
    copy_files(&exe_folder(), &dir).map_err(text)?;
    r.listed(&dir).map_err(text)?;
    let exe = dir.join(EXE);
    for (on, at) in [choice.start_menu, choice.desktop].into_iter().zip(links()) {
        if on { shortcut(&exe, &at).map_err(|e| e.message())?; } else { let _ = fs::remove_file(at); }
    }
    if let Some(old) = before.filter(|o| !same(o, &dir)) { remove_files(&old); }
    Ok(dir)
}
#[tauri::command(async)]
fn setup_remove(keep: bool) -> Result<(), String> {
    let r = Reg::real();
    let dir = r.installed().ok_or("not_installed")?;
    at_rest(&dir, true)?;
    r.forget();
    links().iter().for_each(|l| drop(fs::remove_file(l)));
    if !keep {
        // Only what MeshZ itself wrote, by name.
        let home = settings::home();
        for f in fs::read_dir(&home).into_iter().flatten().flatten() {
            let n = f.file_name().to_string_lossy().into_owned();
            let own = |a: &str, b: &str| n.strip_prefix(a).and_then(|n| n.strip_suffix(b)).is_some_and(|id| id.len() == 8 && id.chars().all(|c| c.is_ascii_hexdigit()));
            if n == "settings.json" || n == "icon.ico" || own("messages-", ".json") || own("messages-", ".broken") || own("history-", ".json") || own("places-", ".locked") { let _ = fs::remove_file(f.path()); }
        }
        for (d, end) in [("backups", ".meshz"), ("map", ".png")] {
            for f in fs::read_dir(home.join(d)).into_iter().flatten().flatten().filter(|f| f.file_name().to_string_lossy().ends_with(end)) { let _ = fs::remove_file(f.path()); }
            let _ = fs::remove_dir(home.join(d));
        }
        let _ = fs::remove_dir(home);
        if !testing() { unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide("Software\\Classes\\AppUserModelId\\Nosfer82.MeshZ").as_ptr()) }; }
        if !testing() { let _ = fs::remove_dir_all(PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("app.meshz").join("EBWebView")); }
    }
    remove_files(&dir);
    finish_later(&dir).map_err(|e| e.to_string())
}
#[tauri::command(async)]
fn choose_folder(window: tauri::WebviewWindow) -> Option<PathBuf> { rfd::FileDialog::new().set_parent(&window).pick_folder() }
#[tauri::command]
fn setup_open() -> Result<(), String> {
    let dir = Reg::real().installed().ok_or("not_installed")?;
    Command::new(dir.join(EXE)).current_dir(&dir).spawn().map(drop).map_err(|e| e.to_string())
}

/// `MeshZ.exe --setup` and `--uninstall`: only this window, no devices.
pub fn run(removes: bool) {
    REMOVES.store(removes, Ordering::Relaxed);
    let web = std::env::temp_dir().join(format!("MeshZ-setup-web-{}", std::process::id()));
    let at = web.clone();
    let app = tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![setup_state, setup_install, setup_remove, setup_open, crate::set_look, choose_folder])
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::App("setup.html".into())).data_directory(at).title("MeshZ").inner_size(600.0, if removes { 330.0 } else { 400.0 })
                .resizable(false).decorations(false).transparent(true).background_color(Color(0, 0, 0, 0)).shadow(true).visible(false).center().build()?;
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("MeshZ setup could not start");
    app.run(move |_, e| if let RunEvent::Exit = e {
        // The browser part lets go of its files a moment after the window.
        for _ in 0..15 {
            if fs::remove_dir_all(&web).is_ok() || !web.exists() { break }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

/// Windows shows web pages with a part of Edge; some older Windows 10 PCs do not have it. Offers Microsoft's own page.
pub fn no_webview() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONWARNING, MB_YESNO, MessageBoxW};
    let text = if greek() { "Το MeshZ χρειάζεται το Microsoft Edge WebView2, που λείπει από αυτόν τον υπολογιστή.\n\nΝα ανοίξει η σελίδα λήψης της Microsoft;" } else { "MeshZ needs Microsoft Edge WebView2, which this PC does not have.\n\nOpen Microsoft’s download page?" };
    if unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("MeshZ").as_ptr(), MB_YESNO | MB_ICONWARNING) } == IDYES {
        let _ = Command::new("explorer.exe").arg("https://developer.microsoft.com/microsoft-edge/webview2/#download").spawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn fill(d: &Path) { for f in FILES { let p = d.join(f); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, "1").unwrap(); } }
    #[test]
    fn files_come_and_go_and_strange_ones_stay() {
        let t = tempfile::tempdir().unwrap();
        let (a, b) = (t.path().join("a"), t.path().join("Φάκελος b"));
        fs::create_dir(&a).unwrap();
        assert!(copy_files(&a, &b).is_err());
        assert!(!b.exists(), "nothing half done");
        fill(&a);
        copy_files(&a, &b).unwrap();
        fs::write(b.join("licences\\mine.txt"), "x").unwrap();
        assert!(suitable(&b).is_ok(), "an update");
        remove_files(&b);
        assert_eq!((fs::read_dir(&b).unwrap().count(), fs::read_dir(b.join("licences")).unwrap().count()), (1, 1));
        assert_eq!(suitable(&b), Err("folder_used"));
        fs::remove_file(b.join("licences\\mine.txt")).unwrap();
        remove_files(&b);
        assert!(!b.exists());
        fs::write(a.join("portable"), "").unwrap();
        assert_eq!(suitable(&a), Err("folder_portable"));
        for p in ["E:\\", "relative", "\\\\server\\share\\x"] { assert_eq!(suitable(Path::new(p)), Err("bad_folder"), "{p}"); }
    }
    #[test]
    fn the_program_goes_after_it_ends() {
        use std::os::windows::fs::OpenOptionsExt;
        let t = tempfile::tempdir().unwrap();
        let d = t.path().join("A & B (1) %x% !y! ελ");
        fs::create_dir_all(d.join("licences")).unwrap();
        for f in [EXE, FILES[3]] { fs::write(d.join(f), "").unwrap(); }
        let hold = |f: &str| fs::OpenOptions::new().read(true).share_mode(1).open(d.join(f)).unwrap();
        let (running, server) = (hold(EXE), hold(FILES[3]));
        finish_later(&d).unwrap();
        std::thread::sleep(Duration::from_secs(3));
        assert!(d.join(EXE).exists());
        drop((running, server));
        let end = Instant::now() + Duration::from_secs(15);
        while d.exists() && Instant::now() < end { std::thread::sleep(Duration::from_millis(200)); }
        assert!(!d.exists());
    }
    #[test]
    fn the_list_in_windows_settings() {
        let r = Reg(format!("Software\\MeshZTest-{}", std::process::id()));
        let d = Path::new("E:\\Φάκελος & άλλα\\MeshZ");
        r.listed(d).unwrap();
        assert_eq!(r.get(UNINSTALL, "UninstallString").unwrap(), "\"E:\\Φάκελος & άλλα\\MeshZ\\MeshZ.exe\" --uninstall");
        assert!(r.installed().is_none(), "the program is not there");
        r.forget();
        assert_eq!(r.get(UNINSTALL, "DisplayName"), None);
        unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(&r.0).as_ptr()) };
    }
    #[test]
    fn a_shortcut_and_who_runs() {
        let t = tempfile::tempdir().unwrap();
        shortcut(&std::env::current_exe().unwrap(), &t.path().join("T.lnk")).unwrap();
        assert!(t.path().join("T.lnk").is_file());
        assert!(!runs(&std::env::current_exe().unwrap()), "we do not count ourselves");
        assert!(runs(Path::new("C:\\Windows\\explorer.exe")) && !runs(&t.path().join("explorer.exe")));
    }
}
