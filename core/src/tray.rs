//! BridgeCraft's icon in the tray of Windows, beside the clock. It has a thread of its own, which
//! sleeps until someone clicks. Elsewhere there is none.
#[cfg(not(windows))]
pub use elsewhere::*;
#[cfg(windows)]
pub use windows_tray::*;

/// What someone chose at the icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Said { Open, Quit }

#[cfg(not(windows))]
mod elsewhere {
    pub struct Icon;
    impl Icon {
        pub fn new(_: [&str; 2], _: impl Fn(super::Said) + 'static + Send) -> Icon { Icon }
        pub fn shows(&self) -> bool { false }
        /// Whether there is only the icon, and no window.
        pub fn rests(&self, _: bool) {}
    }
    pub fn there_is_another() -> bool { false }
    pub fn wake_another() -> bool { false }
}

#[cfg(windows)]
mod windows_tray {
    use super::Said;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering::SeqCst};
    use std::sync::Arc;
    use std::thread::{self, JoinHandle};
    use std::time::Duration;
    use windows::core::{w, HSTRING, PCWSTR};
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
    use windows::Win32::UI::WindowsAndMessaging::*;

    const CLASS: PCWSTR = w!("BridgeCraftTray");
    const ID: u32 = 1;
    const CLICKED: u32 = WM_APP + 1;
    /// From a copy that has just been started, with its version. The answer is 1 if this one opens its window for it.
    const WAKE: u32 = WM_APP + 2;
    /// Windows says the time every so often, until the icon is there.
    const RETRY: usize = 1;
    const RETRY_MS: u32 = 2000;
    const OPEN: usize = 1;
    const QUIT: usize = 2;

    /// What the window's procedure needs. Only the icon's thread has it.
    struct Ours { say: Box<dyn Fn(Said)>, words: [HSTRING; 2], shared: Arc<Shared>, /** Sent to all windows when the taskbar has started again, without our icon. */ taskbar: u32 }
    #[derive(Default)]
    struct Shared { shows: AtomicBool, rests: AtomicBool, stop: AtomicBool, window: AtomicIsize }
    thread_local! { static OURS: RefCell<Option<Ours>> = const { RefCell::new(None) } }

    pub struct Icon { shared: Arc<Shared>, thread: Option<JoinHandle<()>> }

    impl Icon {
        /// `words` are those for opening and quitting. `say` is called on the icon's thread. While another BridgeCraft has an icon there is no
        /// second one: this one comes when that one is gone.
        pub fn new(words: [&str; 2], say: impl Fn(Said) + 'static + Send) -> Icon {
            const AGAIN: Duration = Duration::from_secs(1);
            let shared = Arc::new(Shared::default());
            let (of, words) = (shared.clone(), words.map(HSTRING::from));
            let thread = thread::spawn(move || {
                while there_is_another() {
                    if of.stop.load(SeqCst) { return }
                    thread::park_timeout(AGAIN);
                }
                run(Box::new(say), words, of);
            });
            Icon { shared, thread: Some(thread) }
        }
        /// Only then may the window hide, or nobody could get it back.
        pub fn shows(&self) -> bool { self.shared.shows.load(SeqCst) }
        /// Whether there is only the icon, and no window.
        pub fn rests(&self, yes: bool) { self.shared.rests.store(yes, SeqCst) }
    }

    impl Drop for Icon {
        /// Waits until it is gone. Windows would show the icon of a program that has ended.
        fn drop(&mut self) {
            self.shared.stop.store(true, SeqCst);
            close(&self.shared);
            if let Some(t) = self.thread.take() { t.thread().unpark(); let _ = t.join(); }
        }
    }

    fn close(shared: &Shared) {
        let window = shared.window.load(SeqCst);
        // SAFETY: a window's handle is only a number, and one that is gone gives an error.
        if window != 0 { let _ = unsafe { PostMessageW(Some(HWND(window as _)), WM_CLOSE, WPARAM(0), LPARAM(0)) }; }
    }

    fn another() -> Option<HWND> {
        // SAFETY: only looks for a name, which lives as long as the program.
        unsafe { FindWindowW(CLASS, None) }.ok()
    }
    pub fn there_is_another() -> bool { another().is_some() }

    /// This version as one number, to compare it with that of another copy.
    fn version() -> usize { env!("CARGO_PKG_VERSION").split(['.', '-']).take(3).fold(0, |all, n| all << 16 | n.parse::<u16>().unwrap_or(0) as usize) }

    /// Lets the BridgeCraft that rests in the tray open its window. False if none does. One of another
    /// version quits instead, because people get the one that they started, such as after an update by hand.
    pub fn wake_another() -> bool { wake(version()) }
    fn wake(version: usize) -> bool {
        const PATIENCE: u32 = 2000;
        let Some(window) = another() else { return false };
        let (mut process, mut answer) = (0, 0);
        // SAFETY: both numbers live until after the calls. A window that hangs is given up on.
        unsafe {
            GetWindowThreadProcessId(window, Some(&mut process));
            // Without this Windows would only let its button blink.
            let _ = AllowSetForegroundWindow(process);
            SendMessageTimeoutW(window, WAKE, WPARAM(version), LPARAM(0), SMTO_ABORTIFHUNG, PATIENCE, Some(&mut answer));
        }
        answer == 1
    }

    /// The whole life of the icon. Its window is never shown, and only takes messages.
    fn run(say: Box<dyn Fn(Said)>, words: [HSTRING; 2], shared: Arc<Shared>) {
        // SAFETY: the names live as long as the program, and all calls are on the window's own thread.
        unsafe {
            let Ok(program) = GetModuleHandleW(None) else { return };
            let class = WNDCLASSW { lpfnWndProc: Some(heed), hInstance: program.into(), lpszClassName: CLASS, ..Default::default() };
            // It fails if the class is there already, from an icon before this one.
            RegisterClassW(&class);
            let taskbar = RegisterWindowMessageW(w!("TaskbarCreated"));
            OURS.set(Some(Ours { say, words, shared: shared.clone(), taskbar }));
            let made = CreateWindowExW(Default::default(), CLASS, w!("BridgeCraft"), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(program.into()), None);
            if let Ok(window) = made {
                shared.window.store(window.0 as isize, SeqCst);
                show(window, &shared);
                if shared.stop.load(SeqCst) { close(&shared) }
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
            }
        }
        shared.window.store(0, SeqCst);
        OURS.set(None);
    }

    fn data(window: HWND) -> NOTIFYICONDATAW { NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: ID, ..Default::default() } }

    fn show(window: HWND, shared: &Shared) {
        /// The number that the build gives the app's icon.
        const APP: PCWSTR = PCWSTR(1 as _);
        let mut d = data(window);
        (d.uFlags, d.uCallbackMessage) = (NIF_ICON | NIF_MESSAGE | NIF_TIP, CLICKED);
        for (to, c) in d.szTip.iter_mut().zip("BridgeCraft".encode_utf16()) { *to = c }
        // SAFETY: `d` says how large it is and lives until after the call. Shared icons needn't be freed.
        unsafe {
            d.hIcon = GetModuleHandleW(None).and_then(|p| LoadIconW(Some(p.into()), APP)).or_else(|_| LoadIconW(None, IDI_APPLICATION)).unwrap_or_default();
            let shows = Shell_NotifyIconW(NIM_ADD, &d).as_bool();
            shared.shows.store(shows, SeqCst);
            // Right after login the taskbar may be too busy for it.
            if shows { let _ = KillTimer(Some(window), RETRY); } else { SetTimer(Some(window), RETRY, RETRY_MS, None); }
        }
    }

    fn say(what: Said) { OURS.with_borrow(|o| if let Some(o) = o { (o.say)(what) }) }

    /// Windows calls this for every message of the icon's window.
    unsafe extern "system" fn heed(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            CLICKED => match l.0 as u32 {
                WM_LBUTTONUP => say(Said::Open),
                WM_RBUTTONUP | WM_CONTEXTMENU => if let Some(what) = menu(window) { say(what) },
                _ => {}
            },
            WAKE => {
                let rests = OURS.with_borrow(|o| o.as_ref().is_some_and(|o| o.shared.rests.load(SeqCst)));
                let is_same = w.0 == version();
                if rests { say(if is_same { Said::Open } else { Said::Quit }) }
                return LRESULT((rests && is_same).into());
            }
            WM_TIMER => OURS.with_borrow(|o| if let Some(o) = o { show(window, &o.shared) }),
            WM_DESTROY => {
                // If something else closed it, nobody could get a hidden window back. So it comes back now.
                let alone = OURS.with_borrow(|o| o.as_ref().is_some_and(|o| { o.shared.shows.store(false, SeqCst); o.shared.rests.load(SeqCst) && !o.shared.stop.load(SeqCst) }));
                if alone { say(Said::Open) }
                // SAFETY: as in `show`, and the window is this thread's.
                unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &data(window)); PostQuitMessage(0) }
            }
            _ => {
                OURS.with_borrow(|o| if let Some(o) = o.as_ref().filter(|o| o.taskbar == message && message != 0) { show(window, &o.shared) });
                // SAFETY: what Windows gave is passed on as it was.
                return unsafe { DefWindowProcW(window, message, w, l) };
            }
        }
        LRESULT(0)
    }

    /// Nothing may be borrowed here: messages keep coming in while the menu is open.
    fn menu(window: HWND) -> Option<Said> {
        let [open, quit] = OURS.with_borrow(|o| o.as_ref().map(|o| o.words.clone()))?;
        // SAFETY: the menu is made and destroyed here, and it copies the texts.
        unsafe {
            let menu = CreatePopupMenu().ok()?;
            let _ = AppendMenuW(menu, MF_STRING, OPEN, &open);
            let _ = AppendMenuW(menu, MF_STRING, QUIT, &quit);
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            // Otherwise the menu stays when someone clicks beside it.
            let _ = SetForegroundWindow(window);
            let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, window, None);
            let _ = DestroyMenu(menu);
            match chosen.0 as usize { OPEN => Some(Said::Open), QUIT => Some(Said::Quit), _ => None }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::sync::mpsc;

        /// One test, because there is one icon at a time.
        #[test]
        fn one_icon_at_a_time_that_wakes_only_when_it_rests() {
            const SOON: Duration = Duration::from_secs(20);
            let (send, said) = mpsc::channel();
            let icon = Icon::new(["Open", "Quit"], move |s| { let _ = send.send(s); });
            let start = std::time::Instant::now();
            while !there_is_another() { assert!(start.elapsed() < SOON); thread::sleep(Duration::from_millis(20)) }
            assert!(!wake_another(), "its window is open");
            icon.rests(true);
            assert!(wake_another());
            assert_eq!(said.recv_timeout(SOON), Ok(Said::Open));
            assert!(!wake(version() + 1), "another version opens by itself");
            assert_eq!(said.recv_timeout(SOON), Ok(Said::Quit));
            let waits = Icon::new(["Open", "Quit"], |_| {});
            thread::sleep(Duration::from_millis(100));
            assert!(!waits.shows());
            drop(waits);
            assert!(there_is_another());
            drop(icon);
            assert!(!there_is_another() && !wake_another());
            assert!(said.try_recv().is_err(), "leaving opens nothing");

            let (send, said) = mpsc::channel();
            let icon = Icon::new(["Open", "Quit"], move |s| { let _ = send.send(s); });
            let start = std::time::Instant::now();
            while !there_is_another() { assert!(start.elapsed() < SOON); thread::sleep(Duration::from_millis(20)) }
            icon.rests(true);
            // As a program does that closes every window.
            close(&icon.shared);
            assert_eq!(said.recv_timeout(SOON), Ok(Said::Open));
            while there_is_another() { assert!(start.elapsed() < SOON); thread::sleep(Duration::from_millis(20)) }
            assert!(!icon.shows());
        }
    }
}
