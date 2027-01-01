//! Only one window for one data folder: a second start brings the first one forward and ends. Two would write over each
//! other's settings. A copy with another data folder, such as a portable one, is another program.
//! The same file is in MeshZ and AndroidZ.
use std::{path::Path, time::Duration};
use windows_sys::Win32::{Foundation::{HANDLE, WAIT_ABANDONED_0, WAIT_OBJECT_0}, System::Threading::{CreateEventW, CreateMutexW, SetEvent, WaitForMultipleObjects, WaitForSingleObject}, UI::WindowsAndMessaging::AllowSetForegroundWindow};

/// Held as long as the program runs; Windows lets go of it however it ends.
pub struct First { show: usize, shown: usize }

fn names(app: &str, home: &Path) -> [Vec<u16>; 3] {
    // However the folder is written: capitals, short names, or a link to it.
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| std::path::absolute(home).unwrap_or(home.into())).to_string_lossy().to_lowercase();
    let h = home.trim_end_matches('\\').bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
    ["one", "show", "shown"].map(|w| format!("Local\\{app}-{w}-{h:x}\0").encode_utf16().collect())
}
/// None: another one has this folder, and its window was brought forward.
pub fn first(app: &str, home: &Path) -> Option<First> {
    let _ = std::fs::create_dir_all(home);
    let [one, show, shown] = names(app, home);
    unsafe {
        let one: HANDLE = CreateMutexW(std::ptr::null(), 0, one.as_ptr());
        let (show, shown) = (CreateEventW(std::ptr::null(), 0, 0, show.as_ptr()), CreateEventW(std::ptr::null(), 0, 0, shown.as_ptr()));
        // Without them nobody can tell; a program that does not start would be worse.
        if one.is_null() || show.is_null() || shown.is_null() { return Some(First { show: 0, shown: 0 }) }
        let got = |r: u32| r == WAIT_OBJECT_0 || r == WAIT_ABANDONED_0;
        if !got(WaitForSingleObject(one, 0)) {
            WaitForSingleObject(shown, 0); // an old answer
            AllowSetForegroundWindow(u32::MAX);
            SetEvent(show);
            // It answers at once, or it is just ending, as after an update; then this one takes its place.
            if !got(WaitForMultipleObjects(2, [one, shown].as_ptr(), 0, 10_000)) { return None }
        }
        Some(First { show: show as usize, shown: shown as usize })
    }
}
impl First {
    /// Calls `bring` whenever another one was started.
    pub fn listen(self, bring: impl Fn() + Send + 'static) {
        if self.show == 0 { return }
        std::thread::spawn(move || loop {
            if unsafe { WaitForSingleObject(self.show as HANDLE, u32::MAX) } != WAIT_OBJECT_0 { std::thread::sleep(Duration::from_secs(1)); continue }
            bring();
            unsafe { SetEvent(self.shown as HANDLE) };
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicU32, Ordering}};
    #[test]
    fn a_second_one_calls_the_first_but_only_for_the_same_folder() {
        let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (calls, c) = (Arc::new(AtomicU32::new(0)), a.path().to_path_buf());
        let n = calls.clone();
        first("OneTest", a.path()).unwrap().listen(move || { n.fetch_add(1, Ordering::SeqCst); });
        // Windows gives the same lock again to the same thread, so the others ask from threads of their own.
        let ask = |p: std::path::PathBuf| std::thread::spawn(move || first("OneTest", &p).is_some()).join().unwrap();
        assert!(!ask(c.clone()) && !ask(c.to_string_lossy().to_uppercase().into()));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(ask(b.path().into()));
        assert_eq!(calls.load(Ordering::SeqCst), 2);
    }
    #[test]
    fn one_that_is_ending_makes_room() {
        let a = tempfile::tempdir().unwrap();
        let (p, q) = (a.path().to_path_buf(), a.path().to_path_buf());
        let old = std::thread::spawn(move || { let f = first("OneTest2", &p).is_some(); std::thread::sleep(Duration::from_millis(600)); f });
        std::thread::sleep(Duration::from_millis(200));
        assert!(std::thread::spawn(move || first("OneTest2", &q).is_some()).join().unwrap() && old.join().unwrap());
    }
}
