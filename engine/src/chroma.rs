//! Razer devices through the Chroma SDK's REST server, which comes with Razer Synapse.
//! Experimental: written from Razer's documentation and tested against a stand-in server only.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use vice_lights_core::effects::{Led, Rgba};

use crate::lock;
use crate::rig::{self, Backend, Choice};

pub const URL: &str = "http://localhost:54235/razer/chromasdk";
/// The shortest time between two pictures: every one is a request for each kind of device.
const PACE: Duration = Duration::from_millis(40);
/// Everything is sent anew this often. The server ends a session after 15 seconds of silence.
const AGAIN: Duration = Duration::from_secs(1);
/// There is no "transparent" in Chroma. Clear for this long, the devices get their own lighting back.
const REST: Duration = Duration::from_secs(2);
/// A new session may refuse colours at first.
const SETTLING: Duration = Duration::from_secs(3);

struct Kind {
    path: &'static str,
    name: &'static str,
    effect: &'static str,
    rows: usize,
    columns: usize,
}

/// The server does not say what is plugged in, so every kind is offered.
const KINDS: [Kind; 6] = [
    Kind { path: "keyboard", name: "Razer keyboard", effect: "CHROMA_CUSTOM", rows: 6, columns: 22 },
    Kind { path: "mouse", name: "Razer mouse", effect: "CHROMA_CUSTOM2", rows: 9, columns: 7 },
    Kind { path: "mousepad", name: "Razer mousepad", effect: "CHROMA_CUSTOM", rows: 1, columns: 20 },
    Kind { path: "headset", name: "Razer headset", effect: "CHROMA_CUSTOM", rows: 1, columns: 5 },
    Kind { path: "keypad", name: "Razer keypad", effect: "CHROMA_CUSTOM", rows: 4, columns: 5 },
    Kind { path: "chromalink", name: "Razer Chroma Link", effect: "CHROMA_CUSTOM", rows: 1, columns: 5 },
];

impl Kind {
    fn leds(&self) -> usize {
        self.rows * self.columns
    }

    fn body(&self, colors: &[Rgba]) -> Value {
        let cells: Vec<u32> = colors.iter().map(bgr).collect();
        let param = if self.rows == 1 { json!(cells) } else { json!(cells.chunks(self.columns).collect::<Vec<_>>()) };
        json!({"effect": self.effect, "param": param})
    }
}

fn bgr(&[r, g, b, a]: &Rgba) -> u32 {
    let part = |c: u8| u32::from(c) * u32::from(a) / 255;
    part(r) | part(g) << 8 | part(b) << 16
}

enum Fault {
    /// It answered, but refused.
    Refused,
    Away,
}

fn call(agent: &ureq::Agent, method: &str, url: &str, body: Option<&Value>) -> Result<Value, Fault> {
    let send = |r: ureq::RequestBuilder<ureq::typestate::WithBody>| r.header("Content-Type", "application/json").send(body.map(Value::to_string).unwrap_or_default());
    let answer = match method {
        "POST" => send(agent.post(url)),
        "PUT" => send(agent.put(url)),
        "DELETE" => agent.delete(url).call(),
        _ => agent.get(url).call(),
    };
    let mut answer = answer.map_err(|_| Fault::Away)?;
    if !answer.status().is_success() {
        return Err(Fault::Refused);
    }
    let text = answer.body_mut().read_to_string().map_err(|_| Fault::Away)?;
    Ok(serde_json::from_str(&text).unwrap_or_default())
}

struct Session {
    uri: String,
    since: Instant,
}

impl Session {
    fn open(agent: &ureq::Agent, base: &str, kinds: &[&Kind]) -> Result<Self, Fault> {
        let hello = json!({
            "title": "Vice Lights",
            "description": "Lights that follow the game",
            "author": {"name": "Vice Lights", "contact": "Vice Lights"},
            "device_supported": kinds.iter().map(|k| k.path).collect::<Vec<_>>(),
            "category": "game",
        });
        let answer = call(agent, "POST", base, Some(&hello))?;
        // colours never leave this computer, whatever answers on that port
        let uri = answer["uri"].as_str().filter(|u| ["http://localhost:", "http://127.0.0.1:"].iter().any(|own| u.strip_prefix(own).is_some_and(|rest| !rest.contains('@'))));
        Ok(Self { uri: uri.ok_or(Fault::Refused)?.trim_end_matches('/').into(), since: Instant::now() })
    }
}

#[derive(Default)]
struct Desk {
    frame: Vec<Rgba>,
    new: bool,
    end: bool,
}

/// Talks to the server on a thread of its own, so that a slow answer never holds up the other lights.
fn work(base: &str, agent: &ureq::Agent, kinds: &[&Kind], desk: &(Mutex<Desk>, Condvar)) -> Result<(), Fault> {
    let mut session: Option<Session> = None;
    let mut sent: Vec<Vec<Rgba>> = vec![];
    let mut lit = Instant::now();
    let result = loop {
        let (frame, new) = {
            let (mut desk, _) = desk.1.wait_timeout_while(lock(&desk.0), AGAIN, |d| !d.new && !d.end).unwrap_or_else(|e| e.into_inner());
            if desk.end {
                break Ok(());
            }
            (desk.frame.clone(), std::mem::take(&mut desk.new))
        };
        if frame.iter().any(|c| c[3] > 0) {
            lit = Instant::now();
            if session.is_none() {
                match Session::open(agent, base, kinds) {
                    Ok(s) => session = Some(s),
                    Err(e) => break Err(e),
                }
                sent.clear();
            }
        } else if lit.elapsed() > REST
            && let Some(s) = session.take()
        {
            let _ = call(agent, "DELETE", &s.uri, None);
        }
        let Some(open) = &session else { continue };
        if !new {
            sent.clear();
        }
        let started = Instant::now();
        let (mut rest, mut parts) = (&frame[..], vec![]);
        let mut fault = None;
        for (i, kind) in kinds.iter().enumerate() {
            let (part, others) = rest.split_at(kind.leds().min(rest.len()));
            rest = others;
            if sent.get(i).is_none_or(|old| old != part) {
                match call(agent, "PUT", &format!("{}/{}", open.uri, kind.path), Some(&kind.body(part))) {
                    Err(Fault::Refused) if open.since.elapsed() < SETTLING => {}
                    Err(e) => {
                        fault = Some(e);
                        break;
                    }
                    Ok(_) => {}
                }
            }
            parts.push(part.to_vec());
        }
        if let Some(e) = fault {
            break Err(e);
        }
        sent = parts;
        thread::sleep(PACE.saturating_sub(started.elapsed()));
    };
    if let Some(s) = session {
        let _ = call(agent, "DELETE", &s.uri, None);
    }
    result
}

pub struct Chroma {
    all: Vec<rig::Device>,
    kinds: Vec<&'static Kind>,
    desk: Arc<(Mutex<Desk>, Condvar)>,
    lost: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Chroma {
    pub fn connect(base: &str, choice: &Choice) -> Result<Self, String> {
        let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(2))).http_status_as_error(false).proxy(None).build().new_agent();
        // only asks for the version: nothing is taken over before there is something to show
        call(&agent, "GET", base, None).map_err(|_| "Razer Synapse does not answer. Is it open, with Chroma apps allowed in its settings?")?;
        let (mut all, mut kinds) = (vec![], vec![]);
        for kind in &KINDS {
            let Some(device) = choice.device("Chroma", kind.name.into(), kind.leds(), &all) else { continue };
            if device.on {
                kinds.push(kind);
            }
            all.push(device);
        }
        let (desk, lost) = (Arc::new((Mutex::<Desk>::default(), Condvar::new())), Arc::new(AtomicBool::new(false)));
        let thread = thread::spawn({
            let (base, kinds, desk, lost) = (base.to_string(), kinds.clone(), desk.clone(), lost.clone());
            move || lost.store(work(&base, &agent, &kinds, &desk).is_err(), Ordering::SeqCst)
        });
        Ok(Self { all, kinds, desk, lost, thread: Some(thread) })
    }
}

/// Where a light of a kind without rows lies. The mousepad runs round from the top right, over the bottom.
fn along(kind: &Kind, i: usize) -> (f64, f64) {
    let step = |i: usize| (i % 5) as f64 / 4.0;
    match (kind.path, i / 5) {
        ("mousepad", 0) => (1.0, step(i)),
        ("mousepad", 1) => (1.0 - step(i), 1.0),
        ("mousepad", 2) => (0.0, 1.0 - step(i)),
        ("mousepad", _) => (step(i), 0.0),
        _ => (step(i), 0.5),
    }
}

impl Backend for Chroma {
    fn name(&self) -> &'static str {
        "Chroma"
    }

    fn leds(&self) -> Vec<Led> {
        let place = |device: usize, kind: &'static Kind| {
            (0..kind.leds()).map(move |i| {
                let (x, y) = if kind.rows == 1 { along(kind, i) } else { ((i % kind.columns) as f64 / (kind.columns - 1) as f64, (i / kind.columns) as f64 / (kind.rows - 1) as f64) };
                Led { x, y, device }
            })
        };
        self.kinds.iter().enumerate().flat_map(|(device, kind)| place(device, kind)).collect()
    }

    fn describe(&self) -> Vec<rig::Device> {
        self.all.clone()
    }

    fn show(&mut self, colors: &[Rgba]) -> bool {
        let mut desk = lock(&self.desk.0);
        if desk.frame != colors {
            (desk.frame, desk.new) = (colors.to_vec(), true);
            self.desk.1.notify_one();
        }
        !self.lost.load(Ordering::SeqCst)
    }

    fn lost(&mut self) -> bool {
        self.lost.load(Ordering::SeqCst)
    }
}

impl Drop for Chroma {
    /// Waits for the thread: the plugin may be unloaded right after.
    fn drop(&mut self) {
        lock(&self.desk.0).end = true;
        self.desk.1.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use vice_lights_core::effects::CLEAR;

    use super::*;

    type Log = Arc<Mutex<Vec<(String, Value)>>>;

    /// A stand-in for Razer's server: notes what it is sent. `refuse`: answers every colour with an error.
    fn server(refuse: Arc<AtomicBool>) -> (String, Log) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let (port, log) = (listener.local_addr().unwrap().port(), Log::default());
        let notes = log.clone();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let (mut first, mut length) = (String::new(), 0);
                reader.read_line(&mut first).unwrap();
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).unwrap() == 0 || line.trim().is_empty() {
                        break;
                    }
                    if let Some(n) = line.to_lowercase().strip_prefix("content-length:") {
                        length = n.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let what = first.split(' ').take(2).collect::<Vec<_>>().join(" ");
                let code = if what.starts_with("PUT") && refuse.load(Ordering::SeqCst) { "404 Not Found" } else { "200 OK" };
                lock(&notes).push((what, serde_json::from_slice(&body).unwrap_or_default()));
                let answer = json!({"result": 0, "sessionid": 1, "uri": format!("http://localhost:{port}/s")}).to_string();
                write!(reader.get_mut(), "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
            }
        });
        (format!("http://127.0.0.1:{port}/razer/chromasdk"), log)
    }

    fn until(what: &str, mut done: impl FnMut() -> bool) {
        let since = Instant::now();
        while !done() {
            assert!(since.elapsed() < Duration::from_secs(8), "{what}");
            thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn colours_arrive_and_the_devices_get_their_own_light_back() {
        let (url, log) = server(Arc::default());
        let count = |what: &str| lock(&log).iter().filter(|l| l.0.starts_with(what)).count();
        let choice = Choice::of(&json!({"off": ["Chroma: Razer mouse", "Chroma: Razer headset", "Chroma: Razer keypad", "Chroma: Razer Chroma Link"]}));
        let mut chroma = Chroma::connect(&url, &choice).unwrap();
        let leds = chroma.leds();
        assert_eq!((chroma.describe().len(), leds.len(), leds[132].device), (6, 132 + 20, 1));
        assert!(leds.iter().all(|l| (0.0..=1.0).contains(&l.x) && (0.0..=1.0).contains(&l.y)));

        let mut colors = vec![CLEAR; leds.len()];
        assert!(chroma.show(&colors));
        thread::sleep(Duration::from_millis(200));
        assert_eq!(count("POST"), 0); // nothing to show: nothing taken over

        colors[0] = [255, 0, 0, 255];
        colors[23] = [1, 2, 3, 255]; // second row, second key
        colors[132] = [0, 0, 255, 128]; // the mousepad's first
        assert!(chroma.show(&colors));
        until("the first picture", || count("PUT /s/mousepad") > 0);
        {
            let log = lock(&log);
            let find = |what: &str| &log.iter().find(|l| l.0 == what).unwrap().1;
            assert_eq!(find("POST /razer/chromasdk")["device_supported"], json!(["keyboard", "mousepad"]));
            let keys = find("PUT /s/keyboard");
            assert_eq!((&keys["effect"], keys["param"].as_array().unwrap().len(), keys["param"][5].as_array().unwrap().len()), (&json!("CHROMA_CUSTOM"), 6, 22));
            assert_eq!((&keys["param"][0][0], &keys["param"][1][1]), (&json!(0xFF), &json!(0x030201)));
            assert_eq!((&find("PUT /s/mousepad")["param"][0], find("PUT /s/mousepad")["param"].as_array().unwrap().len()), (&json!(128 << 16), 20));
        }
        until("the session is kept alive", || count("PUT /s/keyboard") > 1);
        assert!(chroma.show(&vec![CLEAR; leds.len()]));
        until("the session ends when nothing is shown", || count("DELETE /s") == 1);
        assert!(chroma.show(&colors));
        until("a new session", || count("POST") == 2 && count("PUT /s/mousepad") > 2);
        drop(chroma);
        assert_eq!(lock(&log).last().unwrap().0, "DELETE /s");
        assert_eq!(count("PUT /s/mouse "), 0);
    }

    #[test]
    fn a_session_that_ended_is_noticed_and_a_missing_server_is_named() {
        let refuse = Arc::new(AtomicBool::new(true));
        let (url, _) = server(refuse);
        let mut chroma = Chroma::connect(&url, &Choice::default()).unwrap();
        let red = vec![[255, 0, 0, 255]; chroma.leds().len()];
        assert!(chroma.show(&red));
        thread::sleep(Duration::from_millis(500));
        assert!(!chroma.lost()); // it may still be settling
        until("lost", || chroma.lost());
        assert!(!chroma.show(&red));
        let free = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert!(Chroma::connect(&format!("http://127.0.0.1:{free}/"), &Choice::default()).is_err_and(|why| why.contains("Synapse")));
    }
}
