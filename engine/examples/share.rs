//! The settings page and the way to Home Assistant as in the game, but with a made-up one: for
//! tools/ha_joint.py, which has a real Home Assistant. Ends when its input is closed.
//!
//!     share <address of Home Assistant> <long-lived token>        with VICE_LIGHTS_HOME set
use std::sync::Arc;

use vice_lights_core::game::{Game, LUCIA};
use vice_lights_core::progress::{progress, stats};
use vice_lights_engine::config::{self, Store};
use vice_lights_engine::ha::Account;
use vice_lights_engine::run::{Engine, Names, Options};
use vice_lights_engine::share::Share;
use vice_lights_engine::web::Page;

fn main() {
    assert!(std::env::var_os("VICE_LIGHTS_HOME").is_some(), "never with the user's own settings");
    let [url, token] = std::env::args().skip(1).collect::<Vec<_>>().try_into().expect("address and token");
    let store = Arc::new(Store::open(config::home(), vec![]));
    let account = Arc::new(Account::new(store.clone()));
    account.use_token(&url, &token).unwrap();
    let engine = Arc::new(Engine::start(store.clone(), account.clone(), Options { game: Box::new(|| None), plugin: true, pc_lights: false, names: Names::default() }));
    let page = Page::serve(store.clone(), account.clone(), engine.clone(), None).unwrap();
    // Every line at 12.12 %, every counter at 14
    let answers: Vec<_> = stats().iter().map(|s| Some(if s.is_float() { 12.12 } else { 14.0 })).collect();
    let game = Game { wanted: 3, vehicle: true, speed: 120, engine: 80, height: 1, character: LUCIA, ..Game::NOON };
    let share = Share::start(store, account, Box::new(move || Some((Some(game), progress(&answers)))), Box::new(|text| eprintln!("{text}")));
    println!("{}", page.origin());
    let _ = std::io::stdin().read_line(&mut String::new());
    drop(share);
    page.stop();
    engine.stop();
}
