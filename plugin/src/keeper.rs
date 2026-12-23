//! What the plugin does beside the game, on a thread of its own: it serves the settings page, opens it in the
//! browser, and puts everything back when the game's window closes. ViceLights.exe is not needed for any of it.
use std::io::Write;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vice_lights_engine::config::Store;
use vice_lights_engine::ha::Account;
use vice_lights_engine::run::Engine;
use vice_lights_engine::web::Page;
use vice_lights_engine::{lock, tools, win};
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GWL_EXSTYLE, GetClassNameW, GetClientRect, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, IsWindowVisible, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT};
use windows::core::BOOL;

/// The runner ends itself soon after its window: every moment counts, and a look costs a few microseconds.
const LOOK: Duration = Duration::from_millis(20);
/// The game has ended when for so long it had no window, and for so long its own loop did not run. Either alone
/// also happens while it changes the way it fills the screen, or loads.
const ENDED: Duration = Duration::from_millis(250);
/// The game's window may not be the first that is there: the largest is looked for again this often.
const LARGEST: Duration = Duration::from_secs(1);
/// The lamps fade back for two seconds. Taken again before that, they would be remembered half way.
const FADED: Duration = Duration::from_millis(2500);
/// What the last end managed. The next start tells it in the loader's log, for which it is too late then.
const LAST: &str = "last-end.txt";

#[derive(Default)]
struct Shared {
    stop: AtomicBool,
    /// Counts the rounds of the game's own loop.
    ticks: AtomicU64,
    /// Something was started from the menu.
    menu: AtomicBool,
    /// The player wants to see the settings.
    open: AtomicBool,
    address: Mutex<String>,
}

pub struct Keeper {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Keeper {
    pub fn start(store: Arc<Store>, account: Arc<Account>, engine: Arc<Engine>) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("vice-lights-keeper".into()).spawn(move || {
            let mut page = None;
            let done = catch_unwind(AssertUnwindSafe(|| keep(&s, &store, &account, &engine, &mut page)));
            if done.is_err() {
                engine.note("the settings page has ended with an error".into());
            }
            if let Some(page) = page {
                page.stop();
            }
        });
        Self { shared, thread: thread.ok() }
    }

    /// The game's thread is alive.
    pub fn tick(&self) {
        self.shared.ticks.fetch_add(1, Ordering::Relaxed);
    }

    /// What is played now was started from the menu: closing the page does not end it.
    pub fn menu_plays(&self) {
        self.shared.menu.store(true, Ordering::Relaxed);
    }

    /// Ends all of this, without waiting for it.
    pub fn end(&self) {
        self.shared.stop.store(true, Ordering::SeqCst);
    }

    /// Shows the settings in the browser. Returns at once.
    pub fn open(&self) {
        self.shared.open.store(true, Ordering::Relaxed);
    }

    /// Where the settings are, "127.0.0.1:47823"; "" as long as they are not. None when it is being written.
    pub fn address(&self) -> Option<String> {
        self.shared.address.try_lock().ok().map(|a| a.clone())
    }
}

impl Drop for Keeper {
    fn drop(&mut self) {
        self.end();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

fn keep(s: &Shared, store: &Arc<Store>, account: &Arc<Account>, engine: &Arc<Engine>, page: &mut Option<Arc<Page>>) {
    let last = store.folder.join(LAST);
    if let Ok(text) = std::fs::read_to_string(&last) {
        engine.note(format!("the last game: {}", text.trim().replace('\n', ", ")));
        let _ = std::fs::remove_file(last);
    }
    let (mut window, mut refused): (Option<Window>, _) = (None, false);
    let now = Instant::now();
    // Since when there is no window, and no tick; and when the largest window was last looked for
    let (mut gone, mut still, mut looked, mut ticks) = (None, now, now, 0);
    // This copy has had the lights; the game has ended, as it seems
    let (mut ours, mut ended): (_, Option<Instant>) = (false, None);
    while !s.stop.load(Ordering::SeqCst) {
        // Only the copy that has the lights: two loaders may each have loaded one
        if page.is_none() && !refused && engine.drives() {
            match Page::serve(store.clone(), account.clone(), engine.clone(), None) {
                Ok(new) => {
                    let address = new.origin().replace("http://", "");
                    engine.note(format!("the settings are at {address}"));
                    *lock(&s.address) = address;
                    *page = Some(new);
                }
                Err(why) => {
                    refused = true;
                    engine.note(format!("the settings page could not be started ({why})"));
                }
            }
        }
        ours |= engine.drives();
        if let Some(page) = &*page {
            if s.menu.swap(false, Ordering::Relaxed) {
                page.let_play();
            }
            page.tidy();
            if s.open.swap(false, Ordering::Relaxed)
                && let Err(why) = win::browse(&page.origin())
            {
                engine.note(format!("the browser could not be opened ({why})"));
            }
        }
        let new = s.ticks.load(Ordering::Relaxed);
        if new != std::mem::replace(&mut ticks, new) {
            still = Instant::now();
        }
        if ticks > 0 {
            let there = window.as_ref().is_some_and(Window::is_there);
            if !there || looked.elapsed() > LARGEST {
                looked = Instant::now();
                // `window` keeps the last one, also when it is gone: without any there was no game yet
                if let Some(largest) = Window::of_the_game() {
                    window = Some(largest);
                    if gone.take().is_some() && ended.is_none() {
                        let _ = std::fs::remove_file(store.folder.join(LAST)); // it only seemed so
                    }
                } else if !there && window.is_some() && gone.is_none() {
                    gone = Some(looked);
                    // At once: the runner may end before the rest of this is done
                    if ours {
                        tell(store, looked, "the window was closed");
                    }
                }
            }
            if ended.is_none() && gone.is_some_and(|since: Instant| since.elapsed() >= ENDED) && still.elapsed() >= ENDED {
                end(store, engine, std::mem::take(&mut ours), gone.unwrap_or_else(Instant::now));
                ended = Some(Instant::now());
                // It comes again with the lights. Nobody can look at it: the game does not run
                if let Some(page) = page.take() {
                    page.stop();
                }
            } else if ended.is_some_and(|since| since.elapsed() >= FADED) && gone.is_none() && still.elapsed() < ENDED {
                ended = None; // it only seemed so
                engine.again();
            }
        }
        std::thread::sleep(LOOK);
    }
    // The loader may unload its plugins as the game ends. A reload in the game has its window, so while there is
    // one the closed programs stay closed: the next start of the plugin knows of them
    if ended.is_none() && window.is_some_and(|w| !w.is_there()) && Window::of_the_game().is_none() {
        end(store, engine, ours, gone.unwrap_or_else(Instant::now));
    }
}

/// For the next start, see `LAST`.
fn tell(store: &Store, since: Instant, what: &str) {
    let _ = std::fs::create_dir_all(&store.folder);
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(store.folder.join(LAST)) {
        let _ = file.write_all(format!("{what} after {} ms\n", since.elapsed().as_millis()).as_bytes());
    }
}

/// The game ends: the lights go back and the closed programs start again. A second copy of the plugin steps back
/// too, or it would take the lights over. The settings program, where it waits for the end, starts the programs
/// and puts back what is left of the room; the PC's lights it knows nothing of.
fn end(store: &Store, engine: &Engine, ours: bool, since: Instant) {
    let tell = |what: &str| {
        if ours {
            tell(store, since, what);
        }
    };
    let reopen = || {
        if ours && !engine.guarded() && !tools::closed(&store.folder).is_empty() {
            tools::reopen(&store.folder);
            tell("the closed programs were started");
        }
    };
    // Both at once, unless a program may be about to be closed this very moment
    let busy = engine.report()["devices"]["scanning"] != false;
    std::thread::scope(|s| {
        if !busy {
            s.spawn(reopen);
        }
        engine.leave();
        tell("the lights were back");
    });
    if busy {
        reopen();
    }
}

/// The game's window. It is only looked at: nothing is put into its messages.
struct Window(isize);

impl Window {
    /// The largest one of this process that can be seen.
    fn of_the_game() -> Option<Self> {
        struct Best(i64, Option<Window>);
        unsafe extern "system" fn look(window: HWND, best: LPARAM) -> BOOL {
            let best = unsafe { &mut *(best.0 as *mut Best) };
            let (mut process, mut area, mut kind) = (0, RECT::default(), [0u16; 128]);
            unsafe {
                GetWindowThreadProcessId(window, Some(&mut process));
                if process != std::process::id() || !IsWindowVisible(window).as_bool() || GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_TRANSPARENT.0) != 0 {
                    return true.into();
                }
                let _ = GetClientRect(window, &mut area);
            }
            let n = unsafe { GetClassNameW(window, &mut kind) } as usize;
            let kind = String::from_utf16_lossy(&kind[..n]);
            let size = i64::from(area.right) * i64::from(area.bottom);
            if size >= best.0 && !["ConsoleWindowClass", "ViceHookOverlay"].contains(&kind.as_str()) {
                *best = Best(size, Some(Window(window.0 as isize)));
            }
            true.into()
        }
        let mut best = Best(0, None);
        let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut best as isize)) };
        best.1
    }

    /// Also while it is minimised, hidden or does not answer.
    fn is_there(&self) -> bool {
        unsafe { IsWindow(Some(HWND(self.0 as *mut _))) }.as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vice_lights_core::game::Game;
    use vice_lights_engine::run::{Names, Options};
    use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, WS_EX_NOACTIVATE, WS_POPUP, WS_VISIBLE};
    use windows::core::{PCWSTR, w};

    /// It counts as visible, but lies beside every screen.
    fn window(kind: PCWSTR, size: i32) -> HWND {
        unsafe { CreateWindowExW(WS_EX_NOACTIVATE, kind, w!("stand-in"), WS_POPUP | WS_VISIBLE, -30000, -30000, size, size, None, None, None, None) }.unwrap()
    }

    #[test]
    fn only_a_game_without_a_window_and_without_ticks_has_ended() {
        let name = format!("keeper-{}", std::process::id());
        let folder = std::env::temp_dir().join(format!("vice-lights-{name}"));
        let store = Arc::new(Store::open(folder.clone(), vec![]));
        let account = Arc::new(Account::new(store.clone()));
        let names = Names { lights: format!("Local\\ViceLights-{name}"), game: format!("Local\\ViceLights-game-{name}") };
        let engine = Arc::new(Engine::start(store.clone(), account.clone(), Options { game: Box::new(|| Some(Game::NOON)), plugin: true, pc_lights: false, names }));
        let keeper = Keeper::start(store, account, engine.clone());
        let ticks = |ms| {
            let since = Instant::now();
            while since.elapsed() < Duration::from_millis(ms) {
                keeper.tick();
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let served = || keeper.address().is_some_and(|a| std::net::TcpStream::connect(a).is_ok());
        let splash = window(w!("STATIC"), 800);
        ticks(500);
        assert!(engine.drives() && served());
        // The largest was not the game's, which is of another kind
        let game = window(w!("EDIT"), 400);
        unsafe { DestroyWindow(splash) }.unwrap();
        ticks(600);
        assert!(engine.drives(), "another window is still there");
        // A slow change of the display mode
        unsafe { DestroyWindow(game) }.unwrap();
        ticks(600);
        assert!(engine.drives(), "the game still runs");
        let told = || std::fs::read_to_string(folder.join(LAST)).unwrap_or_default();
        assert_eq!(told().lines().count(), 1, "noted at once, a runner may be gone before the rest");
        std::thread::sleep(Duration::from_millis(700));
        assert!(!engine.drives(), "the game has ended");
        assert!(told().starts_with("the window was closed after ") && told().contains("the lights were back after "), "{}", told());
        // It only seemed so
        let game = window(w!("EDIT"), 400);
        ticks(1000);
        assert!(!engine.drives(), "the lamps still fade back");
        ticks(2500);
        assert!(engine.drives() && served(), "the lights and the page are back");
        // The loader may unload the plugin first, with the window still there: nothing of ours is left
        drop(keeper);
        engine.stop();
        unsafe { DestroyWindow(game) }.unwrap();
        let _ = std::fs::remove_dir_all(folder);
    }
}
