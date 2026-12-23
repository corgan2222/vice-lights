//! ViceLights.exe: sets up Vice Lights in a window of its own. The plugin does the rest in the game.
//!
//!     ViceLights.exe                 the settings
//!     ViceLights.exe --after <id>    started by the plugin: waits for that game to end and puts the room's
//!                                    lights back, which a plugin that ends with its game cannot do
//!     ViceLights.exe --update        brings the plugin up to date in every runner that has it, and ends
//!     ViceLights.exe --no-window     the settings page alone, for tests; prints its address
#![windows_subsystem = "windows"]
mod runners;

use std::sync::Arc;
use std::time::Duration;

use tao::dpi::LogicalSize;
use tao::event::{Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop};
use tao::platform::windows::IconExtWindows;
use tao::window::{Icon, WindowBuilder};
use vice_lights_engine::config::{self, Store, own_folder};
use vice_lights_engine::ha::Account;
use vice_lights_engine::run::{Engine, Names, Options};
use vice_lights_engine::web::Page;
use vice_lights_engine::{room, tools};
use vice_lights_engine::win::Claim;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Threading::{INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, MB_ICONERROR, MessageBoxW, SW_RESTORE, SetForegroundWindow, ShowWindow};
use windows::core::{HSTRING, w};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| args.iter().any(|a| a == name);
    if let Some(at) = args.iter().position(|a| a == "--after") {
        return after(args.get(at + 1).and_then(|id| id.parse().ok()).unwrap_or(0));
    }
    if has("--update") {
        return update();
    }
    // A settings folder of its own is a copy of its own, as for the lights
    let _one = Claim::take(&Names::default().lights.replace("-lights", "-window"));
    if _one.is_none() && !has("--no-window") {
        unsafe {
            if let Ok(window) = FindWindowW(None, w!("Vice Lights")) {
                let _ = ShowWindow(window, SW_RESTORE);
                let _ = SetForegroundWindow(window);
            }
        }
        return;
    }
    if let Err(why) = start(has("--no-window"), !has("--no-pc-lights")) {
        unsafe { MessageBoxW(None, &HSTRING::from(why), w!("Vice Lights"), MB_ICONERROR) };
    }
}

fn open_store() -> Arc<Store> {
    Arc::new(Store::open(config::home(), vec![]))
}

fn start(no_window: bool, pc_lights: bool) -> Result<(), String> {
    // iCUE's library, for the time without the game
    let icue = own_folder().join("iCUESDK.x64_2019.dll");
    if std::fs::metadata(&icue).map(|m| m.len()).ok() != Some(runners::ICUE.len() as u64) {
        let _ = std::fs::create_dir_all(own_folder()).and_then(|()| std::fs::write(&icue, runners::ICUE));
    }
    let store = open_store();
    let account = Arc::new(Account::new(store.clone()));
    let engine = Engine::start(store.clone(), account.clone(), Options { game: Box::new(|| None), plugin: false, pc_lights, names: Names::default() });
    let page = Page::serve(store, account, Arc::new(engine), Some(Box::new(runners::Runners::default()))).map_err(|e| format!("The settings page could not be started ({e})."))?;
    if no_window {
        println!("{}/", page.origin());
        loop {
            std::thread::park();
        }
    }
    let events = EventLoop::new();
    let window = WindowBuilder::new().with_title("Vice Lights").with_window_icon(Icon::from_resource(1, None).ok()).with_inner_size(LogicalSize::new(1040.0, 860.0)).with_min_inner_size(LogicalSize::new(560.0, 480.0)).build(&events).map_err(|e| e.to_string())?;
    let mut context = wry::WebContext::new(Some(own_folder().join("webview")));
    let view = wry::WebViewBuilder::new_with_web_context(&mut context).with_url(page.origin()).build(&window);
    let _view = view.map_err(|e| format!("The window needs Microsoft Edge WebView2, which is part of Windows 11 and most Windows 10 computers. ({e})"))?;
    let mut page = Some(page);
    events.run(move |event, _, flow| {
        *flow = ControlFlow::Wait;
        if let Event::WindowEvent { event: WindowEvent::CloseRequested, .. } = event {
            window.set_visible(false);
            // Puts every light back before the program ends.
            if let Some(p) = page.take() {
                p.engine.stop();
                if !Claim::held(&Names::default().game) {
                    tools::reopen(&p.store.folder); // otherwise after the game
                }
            }
            *flow = ControlFlow::Exit;
        }
    });
}

/// Brings the plugin up to date in every runner that has it, as the page's button does, and ends. For the
/// build: says what it did, and ends with 1 when a runner could not be changed, as while the game runs.
fn update() {
    let mut failed = false;
    for runner in runners::find(&open_store().get()) {
        let state = runner.state();
        if state["installed"] == true && state["current"] != true {
            let done = runner.install();
            println!("{}: {}", runner.folder.display(), done.as_ref().map_or_else(|why| why.as_str(), |()| "updated"));
            failed |= done.is_err();
        }
    }
    std::process::exit(i32::from(failed));
}

fn after(id: u32) {
    unsafe {
        if let Ok(game) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) {
            WaitForSingleObject(game, INFINITE);
            let _ = CloseHandle(game);
        }
    }
    let store = open_store();
    // The bridge may be busy for a moment. A new game takes care of it itself.
    for _ in 0..3 {
        if Claim::held(&Names::default().game) {
            return;
        }
        if !room::left_behind(&store) {
            break;
        }
        room::recover(store.clone());
        std::thread::sleep(Duration::from_secs(2));
    }
    // An open settings window takes the lights over within this time, and starts the programs when it closes
    std::thread::sleep(Duration::from_secs(2));
    let names = Names::default();
    if !Claim::held(&names.game) && !Claim::held(&names.lights) {
        tools::reopen(&store.folder);
    }
}
