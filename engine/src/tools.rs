//! Other programs that drive lights. OpenRGB cannot win against them while they run, so with the user's
//! consent they are closed while Vice Lights has the lights, and started again after it.
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Wdk::System::Threading::{NtQueryInformationProcess, ProcessCommandLineInformation};
use windows::Win32::Foundation::{CloseHandle, FILETIME, HANDLE, UNICODE_STRING};
use windows::Win32::System::RestartManager::{RM_UNIQUE_PROCESS, RmEndSession, RmRegisterResources, RmShutdown, RmStartSession};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, TerminateProcess, QueryFullProcessImageNameW};
use windows::core::PWSTR;

use crate::{icue, win};

/// How long a program may take to close by itself.
const PATIENCE: Duration = Duration::from_secs(5);

pub struct Tool {
    pub id: &'static str,
    pub name: &'static str,
    programs: &'static [&'static str],
}

/// Only programs of the user's own session: a service cannot be closed without administrator rights.
pub const KNOWN: [Tool; 7] = [
    Tool { id: "icue", name: "iCUE", programs: &["iCUE.exe"] },
    Tool { id: "swarm", name: "ROCCAT Swarm", programs: &["ROCCAT_Swarm_Monitor.exe", "ROCCAT_Swarm.exe"] },
    Tool { id: "synapse", name: "Razer Synapse", programs: &["RazerAppEngine.exe", "Razer Synapse 3.exe"] },
    Tool { id: "ghub", name: "Logitech G HUB", programs: &["lghub.exe", "lghub_agent.exe"] },
    Tool { id: "steelseries", name: "SteelSeries GG", programs: &["SteelSeriesGG.exe", "SteelSeriesGGClient.exe", "SteelSeriesEngine.exe"] },
    Tool { id: "signalrgb", name: "SignalRGB", programs: &["SignalRgb.exe"] },
    Tool { id: "cam", name: "NZXT CAM", programs: &["NZXT CAM.exe"] },
];

impl Tool {
    fn among(&self, all: &[win::Process]) -> Vec<win::Process> {
        all.iter().filter(|p| self.programs.iter().any(|n| p.name.eq_ignore_ascii_case(n))).cloned().collect()
    }
}

/// Those that get in the way of what the user chose: none without OpenRGB, and iCUE and
/// Synapse only where they are not used.
fn disturbing(devices: &Value) -> impl Iterator<Item = &'static Tool> {
    let (openrgb, icue, chroma) = (devices["openrgb"] == true, devices["icue"] == true, devices["chroma"] == true);
    KNOWN.iter().filter(move |t| openrgb && !(icue && t.id == "icue") && !(chroma && t.id == "synapse"))
}

/// For the settings page: what runs, was closed, or has an answer of the user.
pub fn report(devices: &Value, choices: &Value, folder: &Path) -> Value {
    let (all, closed) = (win::processes(), closed(folder));
    disturbing(devices).filter_map(|t| {
        let runs = !t.among(&all).is_empty();
        let shut = !runs && closed.iter().any(|c| c["tool"] == t.id);
        (runs || shut || choices[t.id].is_string()).then(|| json!({"id": t.id, "name": t.name, "runs": runs, "closed": shut, "choice": choices[t.id]}))
    }).collect()
}

/// Those that run and that the user lets us close.
pub fn to_close(devices: &Value, choices: &Value) -> Vec<&'static Tool> {
    let all = win::processes();
    disturbing(devices).filter(|t| choices[t.id] == "close" && !t.among(&all).is_empty()).collect()
}

fn list(folder: &Path) -> PathBuf {
    folder.join("closed.json")
}

/// What was closed and is to be started again.
pub fn closed(folder: &Path) -> Vec<Value> {
    let text = std::fs::read_to_string(list(folder)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

struct Open(HANDLE);
impl Drop for Open {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// How a process was started: its program and what followed on its command line. And its time, which with
/// its number names it for good.
fn look(id: u32) -> Option<(PathBuf, String, FILETIME)> {
    unsafe {
        let process = Open(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, id).ok()?);
        let (mut path, mut size) = ([0u16; 1024], 1024u32);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut size).ok()?;
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        GetProcessTimes(process.0, &mut start, &mut end, &mut kernel, &mut user).ok()?;
        // a UNICODE_STRING with its text right behind it
        let mut line = vec![0u64; 8192];
        let read = NtQueryInformationProcess(process.0, ProcessCommandLineInformation, line.as_mut_ptr().cast::<c_void>(), 65536, &mut 0);
        let text = if read.is_ok() { (*line.as_ptr().cast::<UNICODE_STRING>()).Buffer.to_string().unwrap_or_default() } else { String::new() };
        Some((String::from_utf16_lossy(&path[..size as usize]).into(), arguments(&text), start))
    }
}

/// What follows the program on a command line.
fn arguments(line: &str) -> String {
    let rest = match line.trim_start().strip_prefix('"') {
        Some(quoted) => quoted.split_once('"').map(|(_, rest)| rest),
        None => line.trim_start().split_once(' ').map(|(_, rest)| rest),
    };
    rest.unwrap_or_default().trim().into()
}

/// Closes a program the way Windows does for an update: it is asked first, and ended if it does not follow.
pub fn close(tool: &Tool, folder: &Path) -> Result<(), String> {
    let found = tool.among(&win::processes());
    let refused = || format!("{} could not be closed. If it runs as administrator, close it yourself.", tool.name);
    let known: Vec<_> = found.iter().map(|p| look(p.id).map(|(exe, args, start)| (p, exe, args, start))).collect::<Option<_>>().ok_or_else(refused)?;
    // Noted before, so that nothing is forgotten if we end meanwhile. What another one of them started, that one starts again.
    let mut all = closed(folder);
    for (_, exe, args, _) in known.iter().filter(|(p, ..)| !found.iter().any(|other| other.id == p.parent)) {
        let new = json!({"tool": tool.id, "exe": exe, "args": args});
        if !all.iter().any(|c| c["exe"] == new["exe"]) {
            all.push(new);
        }
    }
    std::fs::write(list(folder), Value::from(all).to_string()).map_err(|_| refused())?;
    let ids: Vec<RM_UNIQUE_PROCESS> = known.iter().map(|(p, _, _, start)| RM_UNIQUE_PROCESS { dwProcessId: p.id, ProcessStartTime: *start }).collect();
    // Windows itself would wait half a minute for one that does not follow
    let asking = std::thread::spawn(move || ask_to_close(&ids));
    let gone = |time| {
        let since = Instant::now();
        while !tool.among(&win::processes()).is_empty() {
            if since.elapsed() > time {
                return false;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        true
    };
    if !gone(PATIENCE) {
        tool.among(&win::processes()).iter().for_each(|p| end(p.id));
    }
    let done = gone(Duration::from_secs(3));
    let _ = asking.join();
    if done { Ok(()) } else { Err(refused()) }
}

fn ask_to_close(ids: &[RM_UNIQUE_PROCESS]) {
    unsafe {
        let (mut session, mut key) = (0, [0u16; 33]);
        if RmStartSession(&mut session, None, PWSTR(key.as_mut_ptr())).is_ok() {
            if RmRegisterResources(session, None, Some(ids), None).is_ok() {
                let _ = RmShutdown(session, 0, None);
            }
            let _ = RmEndSession(session);
        }
    }
}

fn end(id: u32) {
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_TERMINATE, false, id).map(Open) {
            let _ = TerminateProcess(process.0, 0);
        }
    }
}

/// Starts everything again that was closed, as it was started before. The list goes last: if we end meanwhile,
/// the next time starts what is missing.
pub fn reopen(folder: &Path) {
    for one in closed(folder) {
        let exe = PathBuf::from(one["exe"].as_str().unwrap_or_default());
        let Some((name, inside)) = exe.file_name().zip(exe.parent()) else { continue };
        if win::runs(&name.to_string_lossy()) {
            continue;
        }
        if one["tool"] == "icue" {
            let _ = icue::start(); // in the background, whatever it was before
            continue;
        }
        let _ = win::launch(&exe, one["args"].as_str().unwrap_or_default(), inside);
    }
    let _ = std::fs::remove_file(list(folder));
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A launcher reads the game's output through a pipe and takes the game for running until that closes.
    /// A program started from inside the game must not hold on to it.
    #[test]
    fn a_started_program_holds_none_of_our_handles() {
        use windows::Win32::Foundation::{ERROR_BROKEN_PIPE, HANDLE};
        use windows::Win32::Security::SECURITY_ATTRIBUTES;
        use windows::Win32::System::Pipes::{CreatePipe, PeekNamedPipe};
        const NAME: &str = "vice-lights-on-its-own.exe";
        let folder = std::env::temp_dir().join(format!("vice-lights-launch-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join(NAME);
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
        // as the game's own output: every program started the usual way would get it
        let open = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, bInheritHandle: true.into(), ..Default::default() };
        unsafe { CreatePipe(&mut read, &mut write, Some(&open), 0) }.unwrap();
        win::launch(&exe, "--exact tools::tests::stand_in --ignored", &folder).unwrap();
        let since = Instant::now();
        while !win::runs(NAME) && since.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(win::runs(NAME));
        // with our end closed nobody may be left who could write
        unsafe { CloseHandle(write) }.unwrap();
        // Another test may run a short program the usual way this very moment, which gets the pipe for as long
        let (mut left, since) = (Ok(()), Instant::now());
        while left.is_ok() && since.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(100));
            left = unsafe { PeekNamedPipe(read, None, 0, None, None, None) };
        }
        // and it is Explorer's child, not ours: nobody takes it for a part of this program
        let all = win::processes();
        let parents: Vec<String> = all.iter().filter(|p| p.name.eq_ignore_ascii_case(NAME)).filter_map(|p| Some(all.iter().find(|q| q.id == p.parent)?.name.to_lowercase())).collect();
        all.iter().filter(|p| p.name.eq_ignore_ascii_case(NAME)).for_each(|p| end(p.id));
        assert_eq!(parents, ["explorer.exe"]);
        assert_eq!(left.map_err(|e| e.code()), Err(ERROR_BROKEN_PIPE.to_hresult()));
        unsafe { CloseHandle(read) }.unwrap();
        std::thread::sleep(Duration::from_millis(300));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn only_what_gets_in_the_way_is_asked_about() {
        let ids = |devices: Value| disturbing(&devices).map(|t| t.id).collect::<Vec<_>>();
        assert!(ids(json!({"openrgb": false, "icue": true})).is_empty());
        assert!(ids(json!({"openrgb": true, "icue": false})).contains(&"icue"));
        let both = ids(json!({"openrgb": true, "icue": true}));
        assert!(!both.contains(&"icue") && both.contains(&"swarm") && both.contains(&"synapse"));
        assert!(!ids(json!({"openrgb": true, "chroma": true})).contains(&"synapse"));
        assert_eq!(arguments(r#""C:\Program Files\a b.exe" 0 "x y""#), r#"0 "x y""#);
        assert_eq!((arguments(r"C:\a.exe --tray"), arguments(r"C:\a.exe")), ("--tray".into(), String::new()));
    }

    /// Not a test: the program the next one closes and starts again.
    #[test]
    #[ignore]
    fn stand_in() {
        std::thread::sleep(Duration::from_secs(90));
    }

    #[test]
    fn a_program_is_closed_and_comes_back_as_it_was() {
        const NAME: &str = "vice-lights-stand-in.exe";
        const TOOL: Tool = Tool { id: "test", name: "Test", programs: &[NAME] };
        let folder = std::env::temp_dir().join(format!("vice-lights-tools-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let exe = folder.join(NAME);
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let args = ["--exact", "tools::tests::stand_in", "--ignored"];
        win::launch(&exe, &args.join(" "), &folder).unwrap();
        let started = Instant::now();
        while !win::runs(NAME) && started.elapsed() < Duration::from_secs(5) {
            std::thread::sleep(Duration::from_millis(50));
        }
        let since = Instant::now();
        close(&TOOL, &folder).unwrap();
        assert!(since.elapsed() < Duration::from_secs(12), "{:?}", since.elapsed());
        assert!(!win::runs(NAME));
        assert_eq!(closed(&folder)[0]["args"], args.join(" "));
        reopen(&folder);
        assert!(win::runs(NAME) && closed(&folder).is_empty());
        close(&TOOL, &folder).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }
}
