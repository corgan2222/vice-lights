//! Every device of an OpenRGB SDK server, over its protocol version 0, which every release speaks.
//! OpenRGB has no "transparent": a clear colour shows what the light had when we connected.
use std::io::{self, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use vice_lights_core::effects::{CLEAR, Led, Rgb, Rgba, mix};

use crate::rig::{self, Backend, Choice};
use crate::win;

const COUNT: u32 = 0;
const DATA: u32 = 1;
const CLIENT_NAME: u32 = 50;
/// The server says by itself that its devices changed.
const LIST_CHANGED: u32 = 100;
const RESCAN: u32 = 140;
const RESIZE_ZONE: u32 = 1000;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;

struct Part {
    index: u32,
    before: Vec<Rgb>,
}

pub struct OpenRgb {
    sock: TcpStream,
    parts: Vec<Part>,
    all: Vec<rig::Device>,
    leds: Vec<Led>,
}

fn bad(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

const PROGRAM: &str = "OpenRGB.exe";
/// In the settings instead of a path: the user does not want it started, so it is not looked for either.
pub const NOT_WANTED: &str = "none";

/// Whether the server is on this computer.
pub fn here(host: &str) -> bool {
    ["127.0.0.1", "localhost", "::1"].contains(&host)
}

/// The first OpenRGB.exe among these files and folders. No other program is ever taken for it.
fn among(places: impl IntoIterator<Item = PathBuf>) -> Option<PathBuf> {
    let named = |p: &PathBuf| p.is_absolute() && p.is_file() && p.file_name().is_some_and(|n| n.eq_ignore_ascii_case(PROGRAM));
    places.into_iter().flat_map(|p| [p.join(PROGRAM), p]).find(named)
}

/// Looks for OpenRGB: the one that runs, then where programs usually are, and what Windows knows about them.
pub fn find() -> Option<PathBuf> {
    let running = win::processes().into_iter().filter(|p| p.name.eq_ignore_ascii_case(PROGRAM)).filter_map(|p| win::program_of(p.id));
    let usual = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)", "LOCALAPPDATA"].into_iter().filter_map(std::env::var_os).flat_map(|p| ["OpenRGB", "Programs/OpenRGB"].map(|d| Path::new(&p).join(d)));
    // where `download` puts it: at the top, or in the one folder the archive has
    let own = crate::config::own_folder().join("OpenRGB");
    let inside = std::fs::read_dir(&own).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    among(running.chain(usual).chain([own]).chain(inside).chain(win::app_path(PROGRAM))).or_else(|| among(win::installed()))
}

/// Starts OpenRGB in the tray with its SDK server on. False when there is nothing to start: no program was
/// chosen, it runs already, or the server is on another computer.
pub fn start(exe: &Path, host: &str, port: u16) -> Result<bool, String> {
    let Some(name) = exe.file_name().filter(|_| exe.is_absolute() && here(host)) else { return Ok(false) };
    if win::runs(&name.to_string_lossy()) {
        return Ok(false);
    }
    let started = win::launch(exe, &format!("--startminimized --server --server-port {port}"), exe.parent().unwrap_or(exe));
    started.map(|()| true).map_err(|_| "OpenRGB could not be started. Is it still installed?".into())
}

const RELEASE: &str = "https://codeberg.org/api/v1/repos/OpenRGB/OpenRGB/releases/latest";
const FILES: &str = "https://codeberg.org/OpenRGB/OpenRGB/releases/download/";

/// Address and size of the Windows program in what the project says about its newest release.
fn windows_zip(release: &Value) -> Option<(&str, u64)> {
    release["assets"].as_array()?.iter().find_map(|a| {
        let (name, url) = (a["name"].as_str()?, a["browser_download_url"].as_str()?);
        (name.contains("_Windows_64_") && name.ends_with(".zip") && url.starts_with(FILES)).then_some((url, a["size"].as_u64()?))
    })
}

fn fetch(url: &str, most: u64) -> Result<Vec<u8>, String> {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    let agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(600))).https_only(true).tls_config(tls).build().new_agent();
    let got = agent.get(url).call().and_then(|mut r| r.body_mut().with_config().limit(most).read_to_vec());
    got.map_err(|e| format!("OpenRGB could not be downloaded ({e})."))
}

/// Unpacks into a folder of its own, which is replaced. Where the program is then.
fn unpack(zip: &[u8], folder: &Path) -> Result<PathBuf, String> {
    use std::os::windows::process::CommandExt;
    let failed = |e: io::Error| format!("OpenRGB could not be unpacked ({e}).");
    if folder.exists() {
        std::fs::remove_dir_all(folder).map_err(failed)?;
    }
    std::fs::create_dir_all(folder).map_err(failed)?;
    let file = folder.join("download.zip");
    std::fs::write(&file, zip).map_err(failed)?;
    // Windows has its own tar, which reads .zip as well and never writes outside the folder
    let tar = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32\\tar.exe");
    let done = std::process::Command::new(tar).arg("-xf").arg(&file).arg("-C").arg(folder).creation_flags(0x0800_0000).status().map_err(failed)?;
    let _ = std::fs::remove_file(&file);
    // at the top, or in the one folder the archive has
    let inside = std::fs::read_dir(folder).map_err(failed)?.flatten().map(|e| e.path());
    let exe = std::iter::once(folder.to_path_buf()).chain(inside).map(|p| p.join("OpenRGB.exe")).find(|p| p.is_file());
    exe.filter(|_| done.success()).ok_or("OpenRGB could not be unpacked (the archive is not as expected).".into())
}

/// Gets the newest OpenRGB from its own project and unpacks it. Where its program is then.
pub fn download(folder: &Path) -> Result<PathBuf, String> {
    let release: Value = serde_json::from_slice(&fetch(RELEASE, 4 << 20)?).unwrap_or_default();
    let (url, size) = windows_zip(&release).ok_or("OpenRGB's newest release has no program for Windows.")?;
    let zip = fetch(url, 200 << 20)?;
    if zip.len() as u64 != size {
        return Err("OpenRGB could not be downloaded (the file is not complete).".into());
    }
    unpack(&zip, folder)
}

/// Asks a running OpenRGB to look for its devices anew: some take its colours only after it has set them up,
/// and another program that was closed meanwhile undid that.
pub fn rescan(host: &str, port: u16) {
    let time = Duration::from_millis(1500);
    let sock = (host, port).to_socket_addrs().ok().into_iter().flatten().find_map(|a| TcpStream::connect_timeout(&a, time).ok());
    if let Some(mut sock) = sock {
        let _ = sock.write_all(&[&b"ORGB"[..], &0u32.to_le_bytes(), &RESCAN.to_le_bytes(), &0u32.to_le_bytes()].concat());
        std::thread::sleep(Duration::from_millis(500)); // so that we do not get the list from before
    }
}

impl OpenRgb {
    pub fn connect(host: &str, port: u16, choice: &Choice) -> Result<Self, String> {
        let time = Duration::from_millis(1500);
        let sock = (host, port).to_socket_addrs().ok().into_iter().flatten().find_map(|a| TcpStream::connect_timeout(&a, time).ok());
        let sock = sock.ok_or("No OpenRGB SDK server. Start OpenRGB and switch on its SDK server.")?;
        let mut rgb = Self { sock, parts: vec![], all: vec![], leds: vec![] };
        rgb.find(choice, time).map_err(|e| format!("OpenRGB answered in a way this mod does not understand ({e})."))?;
        Ok(rgb)
    }

    fn send(&mut self, device: u32, packet: u32, data: &[u8]) -> io::Result<()> {
        let mut out = b"ORGB".to_vec();
        [device, packet, data.len() as u32].iter().for_each(|n| out.extend(n.to_le_bytes()));
        out.extend(data);
        self.sock.write_all(&out)
    }

    /// The data of the next answer to `packet`; news the server sends by itself is skipped.
    fn receive(&mut self, packet: u32) -> io::Result<Vec<u8>> {
        loop {
            let mut head = [0; 16];
            self.sock.read_exact(&mut head)?;
            let number = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
            if &head[..4] != b"ORGB" || number(12) > 8 << 20 {
                return Err(bad("not an OpenRGB answer"));
            }
            let mut data = vec![0; number(12) as usize];
            self.sock.read_exact(&mut data)?;
            if number(8) == packet {
                return Ok(data);
            }
        }
    }

    fn find(&mut self, choice: &Choice, time: Duration) -> io::Result<()> {
        self.sock.set_read_timeout(Some(time))?;
        self.sock.set_write_timeout(Some(time))?;
        self.sock.set_nodelay(true)?;
        self.send(0, CLIENT_NAME, b"Vice Lights\0")?;
        self.send(0, COUNT, &[])?;
        let count = self.receive(COUNT)?.first_chunk().map(|c| u32::from_le_bytes(*c)).ok_or_else(|| bad("no count"))?;
        for index in 0..count.min(64) {
            self.send(index, DATA, &[])?;
            let cut = || bad("a device's description is cut short");
            let mut found = controller(&self.receive(DATA)?).ok_or_else(cut)?;
            // How many lights hang on a socket, OpenRGB cannot know: the user says so here or there
            let sizes = choice.sockets[Choice::id("OpenRGB", &found.name, &self.all)].clone();
            let mut resized = false;
            for (zone, z) in found.zones.iter().enumerate().filter(|(_, z)| z.most > z.least) {
                let want = sizes[&z.name].as_u64().unwrap_or(0) as usize;
                if want > 0 && want != z.leds && (z.least..=z.most).contains(&want) {
                    self.send(index, RESIZE_ZONE, &[(zone as u32).to_le_bytes(), (want as u32).to_le_bytes()].concat())?;
                    resized = true;
                }
            }
            if resized {
                self.send(index, DATA, &[])?;
                found = controller(&self.receive(DATA)?).ok_or_else(cut)?;
            }
            let Controller { name, places, before, zones } = found;
            let sockets: Vec<_> = zones.iter().filter(|z| z.most > z.least).map(|z| (z.name.clone(), z.leds, z.most)).collect();
            if places.is_empty() && sockets.is_empty() {
                continue;
            }
            let Some(mut found) = choice.device("OpenRGB", name, places.len(), &self.all) else { continue };
            found.sockets = sockets;
            self.all.push(found.clone());
            if !found.on || places.is_empty() {
                continue; // nothing is sent to it, so whatever else controls it keeps it
            }
            self.send(index, CUSTOM_MODE, &[])?; // the mode in which single lights can be set
            let device = self.parts.len();
            self.leds.extend(places.into_iter().map(|(x, y)| Led { x, y, device }));
            self.parts.push(Part { index, before });
        }
        Ok(())
    }

    fn update(&mut self, colors: &[Rgba]) -> io::Result<()> {
        let mut rest = colors.iter();
        let packets: Vec<(u32, Vec<u8>)> = self.parts.iter().map(|p| {
            let mut body = (p.before.len() as u16).to_le_bytes().to_vec();
            for (&before, &[r, g, b, a]) in p.before.iter().zip(rest.by_ref()) {
                body.extend(mix(before, [r, g, b], f64::from(a) / 255.0));
                body.push(0);
            }
            (p.index, [(body.len() as u32 + 4).to_le_bytes().to_vec(), body].concat())
        }).collect();
        packets.iter().try_for_each(|(index, data)| self.send(*index, UPDATE_LEDS, data))
    }
}

impl Backend for OpenRgb {
    fn name(&self) -> &'static str {
        "OpenRGB"
    }

    fn leds(&self) -> Vec<Led> {
        self.leds.clone()
    }

    fn describe(&self) -> Vec<rig::Device> {
        self.all.clone()
    }

    fn show(&mut self, colors: &[Rgba]) -> bool {
        self.update(colors).is_ok()
    }

    /// Also when the server's devices changed: its numbers for them mean something else then.
    fn lost(&mut self) -> bool {
        let mut news = [0; 4096];
        if self.sock.set_nonblocking(true).is_err() {
            return true;
        }
        let read = self.sock.peek(&mut news);
        let state = match read {
            Ok(0) => true, // closed
            Ok(n) => {
                let changed = news[..n].windows(12).any(|w| &w[..4] == b"ORGB" && w[8..12] == LIST_CHANGED.to_le_bytes());
                let _ = self.sock.read(&mut news);
                changed
            }
            Err(e) => e.kind() != io::ErrorKind::WouldBlock,
        };
        self.sock.set_nonblocking(false).is_err() || state
    }
}

impl Drop for OpenRgb {
    fn drop(&mut self) {
        let _ = self.update(&vec![CLEAR; self.leds.len()]);
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(part)
    }
    fn short(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?).into())
    }
    fn long(&mut self) -> Option<usize> {
        Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?) as usize)
    }
    fn text(&mut self) -> Option<String> {
        let n = self.short()?;
        let bytes = self.take(n)?;
        Some(String::from_utf8_lossy(bytes.split(|b| *b == 0).next()?).into())
    }
}

struct Zone {
    name: String,
    leds: usize,
    least: usize,
    most: usize,
}

struct Controller {
    name: String,
    /// x and y of every light from 0 to 1.
    places: Vec<(f64, f64)>,
    /// The colours they have now.
    before: Vec<Rgb>,
    zones: Vec<Zone>,
}

/// A device's description.
fn controller(data: &[u8]) -> Option<Controller> {
    let mut r = Reader(data);
    r.take(8)?; // size, type
    let name = r.text()?;
    for _ in 0..4 {
        r.text()?; // description, version, serial, location
    }
    let modes = r.short()?;
    r.take(4)?; // active mode
    for _ in 0..modes {
        r.text()?;
        r.take(9 * 4)?; // value, flags, speed min and max, colours min and max, speed, direction, colour mode
        let colors = r.short()?;
        r.take(4 * colors)?;
    }
    let (mut places, mut zones) = (vec![], vec![]);
    for _ in 0..r.short()? {
        let zone = r.text()?;
        r.take(4)?; // type
        let (least, most, count) = (r.long()?, r.long()?, r.long()?);
        if count > data.len() {
            return None;
        }
        zones.push(Zone { name: zone, leds: count, least, most });
        // along the strip, or where a keyboard's map has it
        let first = places.len();
        places.extend((0..count).map(|i| (i as f64 / count.saturating_sub(1).max(1) as f64, 0.5)));
        let size = r.short()?;
        if size > 0 {
            let mut map = Reader(r.take(size)?);
            let (height, width) = (map.long()?, map.long()?);
            let part = |i: usize, n: usize| i as f64 / n.saturating_sub(1).max(1) as f64;
            for i in 0..height.checked_mul(width)? {
                let led = map.long()?;
                if led < count {
                    places[first + led] = (part(i % width, width), part(i / width, height));
                }
            }
        }
    }
    for _ in 0..r.short()? {
        r.text()?; // the lights' names
        r.take(4)?;
    }
    let mut colors = vec![];
    for _ in 0..r.short()? {
        colors.push(r.take(4)?[..3].try_into().ok()?);
    }
    colors.resize(places.len(), [0; 3]);
    Some(Controller { name, places, before: colors, zones })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn text(s: &str) -> Vec<u8> {
        [&(s.len() as u16 + 1).to_le_bytes()[..], s.as_bytes(), &[0]].concat()
    }
    fn longs(n: &[u32]) -> Vec<u8> {
        n.iter().flat_map(|n| n.to_le_bytes()).collect()
    }

    /// A device as OpenRGB describes it: zones are lights and, with a map, its height, width and cells.
    fn description(name: &str, zones: &[(u32, Option<(u32, u32, &[u32])>)], colors: &[Rgb]) -> Vec<u8> {
        let mut b = longs(&[5]);
        [name, "desc", "1.0", "serial", "HID: x"].iter().for_each(|t| b.extend(text(t)));
        b.extend([2, 0]);
        b.extend(longs(&[0]));
        for (mode, count) in [("Direct", 0u16), ("Rainbow", 2)] {
            b.extend(text(mode));
            b.extend(longs(&[0, 1, 0, 100, 0, 2, 50, 0, 1]));
            b.extend(count.to_le_bytes());
            b.extend(vec![7; 4 * count as usize]);
        }
        b.extend((zones.len() as u16).to_le_bytes());
        let mut total = 0;
        for (leds, map) in zones {
            b.extend(text("Zone"));
            b.extend(longs(&if *leds == 0 { [1, 0, 204, 0] } else { [1, *leds, *leds, *leds] }));
            match map {
                Some((h, w, cells)) => {
                    b.extend((8 + 4 * cells.len() as u16).to_le_bytes());
                    b.extend(longs(&[*h, *w]));
                    b.extend(longs(cells));
                }
                None => b.extend([0, 0]),
            }
            total += leds;
        }
        b.extend((total as u16).to_le_bytes());
        (0..total).for_each(|i| b.extend([text(&format!("LED {i}")), longs(&[i])].concat()));
        b.extend((colors.len() as u16).to_le_bytes());
        colors.iter().for_each(|c| b.extend([c[0], c[1], c[2], 0]));
        [longs(&[b.len() as u32 + 4]), b].concat()
    }

    /// Asks the real project, so only by hand: cargo test -p vice-lights-engine --lib -- --ignored --nocapture
    #[test]
    #[ignore]
    fn the_project_has_a_release_for_windows() {
        let release: Value = serde_json::from_slice(&fetch(RELEASE, 4 << 20).unwrap()).unwrap();
        println!("{:?}", windows_zip(&release).unwrap());
    }

    /// Looks on this computer, so only by hand, as the one above.
    #[test]
    #[ignore]
    fn it_is_found_here() {
        println!("running or usual: {:?}\nregistry: {:?} {:?}", find(), win::app_path(PROGRAM), among(win::installed()));
    }

    #[test]
    fn nothing_but_openrgb_is_taken_for_it() {
        let folder = std::env::temp_dir().join(format!("vice-lights-find-{}", std::process::id()));
        let (wrong, right) = (folder.join("OpenRGB Tools"), folder.join("a/OpenRGB Windows 64-bit"));
        [&wrong, &right].iter().for_each(|d| std::fs::create_dir_all(d).unwrap());
        for name in ["OpenRGBSetup.exe", "evil.exe"] {
            std::fs::write(wrong.join(name), "program").unwrap();
        }
        assert_eq!(among([folder.join("missing"), wrong.clone(), wrong.join("evil.exe"), wrong.join("OpenRGBSetup.exe"), "OpenRGB.exe".into()]), None);
        std::fs::write(right.join("openrgb.exe"), "program").unwrap();
        assert!(among([wrong.clone(), right.clone()]).is_some_and(|p| p.starts_with(&right) && p.is_file()));
        assert_eq!(among([wrong, right.join("openrgb.exe")]), Some(right.join("openrgb.exe"))); // its file, as the registry names it
        assert_eq!(start(Path::new(NOT_WANTED), "127.0.0.1", 1), Ok(false));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_newest_release_is_chosen_and_unpacked() {
        let asset = |name: &str, base: &str| serde_json::json!({"name": name, "size": 7, "browser_download_url": format!("{base}{name}")});
        let all = |last| serde_json::json!({"assets": [asset("OpenRGB_1.1_Windows_32_8e.zip", FILES), asset("OpenRGB_1.1_Windows_64_8e.msi", FILES), last]});
        assert_eq!(windows_zip(&all(asset("OpenRGB_1.1_Windows_64_8e.zip", FILES))), Some((&*format!("{FILES}OpenRGB_1.1_Windows_64_8e.zip"), 7)));
        assert_eq!(windows_zip(&all(asset("OpenRGB_1.1_Windows_64_8e.zip", "https://evil.example/"))), None);
        let home = std::env::temp_dir().join(format!("vice-lights-unpack-{}", std::process::id()));
        let inner = home.join("in\\OpenRGB Windows 64-bit");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(inner.join("OpenRGB.exe"), "program").unwrap();
        let made = std::process::Command::new("C:\\Windows\\System32\\tar.exe").current_dir(home.join("in")).args(["-a", "-cf", "..\\a.zip", "*"]).status().unwrap();
        assert!(made.success());
        let zip = std::fs::read(home.join("a.zip")).unwrap();
        assert!(zip.starts_with(b"PK"));
        for _ in 0..2 {
            let exe = unpack(&zip, &home.join("out")).unwrap(); // the second time over the first
            assert!(exe.ends_with("OpenRGB Windows 64-bit\\OpenRGB.exe") && std::fs::read(exe).unwrap() == b"program");
        }
        assert!(unpack(b"no archive", &home.join("out")).is_err());
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn openrgb_is_only_started_when_it_can_be() {
        let here = std::env::current_exe().unwrap(); // runs, as this very test
        assert_eq!(start(Path::new(""), "127.0.0.1", 1), Ok(false));
        assert_eq!(start(&here, "127.0.0.1", 1), Ok(false));
        let gone = here.with_file_name("no-openrgb-here.exe");
        assert_eq!(start(&gone, "192.168.0.9", 1), Ok(false));
        assert!(start(&gone, "127.0.0.1", 1).is_err());
    }

    #[test]
    fn reads_devices_and_sets_colours_and_puts_them_back() {
        let none = u32::MAX;
        let devices = vec![
            description("Keyboard", &[(4, Some((2, 3, &[0, 1, 2, 3, none, none])))], &[[9; 3]; 4]),
            description("Strip", &[(3, None), (2, None)], &[[10, 20, 30]; 5]),
            description("No lights", &[], &[]),
        ];
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut c, _) = listener.accept().unwrap();
            let mut got = vec![];
            let head = |d: u32, p: u32, n: usize| [b"ORGB".to_vec(), longs(&[d, p, n as u32])].concat();
            let mut h = [0; 16];
            while c.read_exact(&mut h).is_ok() {
                let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
                let mut data = vec![0; n(12) as usize];
                c.read_exact(&mut data).unwrap();
                match n(8) {
                    COUNT => {
                        c.write_all(&head(0, 100, 0)).unwrap(); // news nobody asked for comes first
                        c.write_all(&[head(0, COUNT, 4), longs(&[devices.len() as u32])].concat()).unwrap();
                    }
                    DATA => c.write_all(&[head(n(4), DATA, devices[n(4) as usize].len()), devices[n(4) as usize].clone()].concat()).unwrap(),
                    _ => {}
                }
                got.push((n(4), n(8), data));
            }
            got
        });
        let mut rgb = OpenRgb::connect("127.0.0.1", port, &Choice::default()).unwrap();
        assert_eq!(rgb.describe().iter().map(|d| (d.name.as_str(), d.leds)).collect::<Vec<_>>(), [("Keyboard", 4), ("Strip", 5)]);
        assert_eq!(rgb.leds.iter().map(|l| l.x).collect::<Vec<_>>(), [0.0, 0.5, 1.0, 0.0, 0.0, 0.5, 1.0, 0.0, 1.0]);
        let (red, clear) = ([255, 0, 0, 255], CLEAR);
        assert!(rgb.show(&[red, red, red, red, [0, 0, 255, 255], clear, [200, 0, 0, 128], clear, clear]));
        drop(rgb);
        let got = server.join().unwrap();
        let updates: Vec<_> = got.iter().filter(|g| g.1 == UPDATE_LEDS).collect();
        assert_eq!(updates[0].2[4..], [&[4, 0][..], &[255, 0, 0, 0].repeat(4)].concat());
        assert_eq!(updates[1].2[6..18], [0, 0, 255, 0, 10, 20, 30, 0, 105, 10, 15, 0]);
        assert_eq!(updates.last().unwrap().2[6..10], [10, 20, 30, 0]); // closing puts the colours back
        assert_eq!(got.iter().filter(|g| g.1 == CUSTOM_MODE).map(|g| g.0).collect::<Vec<_>>(), [0, 1]);
    }

    /// A strip controller with nothing entered yet is listed, and gets the lights the user says it has.
    #[test]
    fn sockets_get_the_number_of_lights_the_user_enters() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let mut sizes = vec![];
            for _ in 0..2 {
                let (mut c, _) = listener.accept().unwrap();
                let mut leds = 0;
                let mut h = [0; 16];
                while c.read_exact(&mut h).is_ok() {
                    let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
                    let mut data = vec![0; n(12) as usize];
                    c.read_exact(&mut data).unwrap();
                    let answer = match n(8) {
                        COUNT => longs(&[1]),
                        DATA => description("Node", &[(leds, None)], &vec![[0; 3]; leds as usize]),
                        RESIZE_ZONE => {
                            leds = u32::from_le_bytes(data[4..8].try_into().unwrap());
                            sizes.push(data.clone());
                            continue;
                        }
                        UPDATE_LEDS => {
                            c.write_all(&[b"ORGB".to_vec(), longs(&[0, LIST_CHANGED, 0])].concat()).unwrap();
                            continue;
                        }
                        _ => continue,
                    };
                    c.write_all(&[b"ORGB".to_vec(), longs(&[0, n(8), answer.len() as u32]), answer].concat()).unwrap();
                }
            }
            sizes
        });
        let rgb = OpenRgb::connect("127.0.0.1", port, &Choice::default()).unwrap();
        assert_eq!((rgb.describe()[0].leds, rgb.describe()[0].sockets.clone()), (0, vec![("Zone".into(), 0, 204)]));
        drop(rgb);
        let choice = Choice::of(&serde_json::json!({"sockets": {"OpenRGB: Node": {"Zone": 60}}}));
        let mut rgb = OpenRgb::connect("127.0.0.1", port, &choice).unwrap();
        assert_eq!((rgb.leds.len(), rgb.describe()[0].leds), (60, 60));
        assert!(!rgb.lost());
        assert!(rgb.show(&[[1, 2, 3, 255]; 60]));
        std::thread::sleep(Duration::from_millis(100));
        assert!(rgb.lost()); // the server said that its devices changed
        drop(rgb);
        assert_eq!(server.join().unwrap(), [longs(&[0, 60])]);
    }

    #[test]
    fn a_description_that_is_cut_short_is_refused() {
        let whole = description("Strip", &[(3, None)], &[[1; 3]; 3]);
        assert!(controller(&whole).is_some());
        assert!((0..whole.len()).all(|n| controller(&whole[..n]).is_none()));
    }
}
