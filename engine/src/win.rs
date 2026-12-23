//! The few Windows calls shared by the parts.
use std::ffi::{CStr, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, FreeLibrary, GetLastError, HANDLE, HMODULE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW, GetProcAddress,
    LoadLibraryW,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_SAM_FLAGS, RRF_RT_REG_SZ, RegCloseKey, RegEnumKeyW, RegGetValueW,
    RegOpenKeyExW,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, ReleaseMutex, SYNCHRONIZATION_SYNCHRONIZE, WaitForSingleObject};
use windows::core::{HSTRING, PCSTR, PCWSTR};

/// A loaded library. It stays until the process ends unless `free` is called.
#[derive(Clone, Copy)]
pub struct Library(HMODULE);

impl Library {
    pub fn load(path: &Path) -> Option<Self> {
        unsafe { LoadLibraryW(&HSTRING::from(path)) }.ok().map(Self)
    }

    /// # Safety
    /// Nothing of the library may be used or still run after this.
    pub unsafe fn free(self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }

    /// # Safety
    /// `F` must be the function pointer type of that export.
    pub unsafe fn get<F: Copy>(&self, name: &CStr) -> Option<F> {
        assert_eq!(size_of::<F>(), size_of::<*const c_void>());
        unsafe { GetProcAddress(self.0, PCSTR(name.as_ptr().cast())) }.map(|p| unsafe { std::mem::transmute_copy(&p) })
    }
}

fn file_name(module: Option<HMODULE>) -> PathBuf {
    let mut buf = [0u16; 1024];
    let n = unsafe { GetModuleFileNameW(module, &mut buf) } as usize;
    std::ffi::OsString::from_wide(&buf[..n]).into()
}

/// The file this code was loaded from: the plugin, or the program.
pub fn this_file() -> PathBuf {
    file_name(Some(this_module()))
}

/// The file this code is in, as Windows knows it while it is loaded.
pub fn this_module() -> HMODULE {
    let mut module = HMODULE::default();
    let flags = GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    let _ = unsafe { GetModuleHandleExW(flags, PCWSTR(this_file as *const u16), &mut module) };
    module
}

/// The program this runs in: the runner, or ours.
pub fn program_file() -> PathBuf {
    file_name(None)
}

/// A name in the user's session. `take` has one holder at a time, `join` any number.
pub struct Claim(HANDLE);
unsafe impl Send for Claim {}

impl Claim {
    pub fn take(name: &str) -> Option<Self> {
        let handle = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) };
        let taken = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let claim = Self(handle.ok()?);
        (!taken).then_some(claim)
    }

    pub fn join(name: &str) -> Option<Self> {
        unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.ok().map(Self)
    }

    /// Whether anybody holds it.
    pub fn held(name: &str) -> bool {
        unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &HSTRING::from(name)) }.map(Self).is_ok()
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

/// One at a time, among all programs of this user. Ends with the thread's hold on it, also when that crashes.
pub struct Turn(HANDLE);

impl Turn {
    /// None when it did not come in time, or Windows refuses it, as between a program run as administrator and
    /// one that is not.
    pub fn wait(name: &str, time: Duration) -> Option<Self> {
        let turn = unsafe { CreateMutexW(None, false, &HSTRING::from(name)) }.ok()?;
        let came = unsafe { WaitForSingleObject(turn, time.as_millis() as u32) };
        if came == WAIT_OBJECT_0 || came == WAIT_ABANDONED {
            return Some(Self(turn));
        }
        let _ = unsafe { CloseHandle(turn) };
        None
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

#[derive(Clone)]
pub struct Process {
    pub id: u32,
    pub parent: u32,
    pub name: String,
}

/// Every program that runs.
pub fn processes() -> Vec<Process> {
    use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
    let mut all = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return all };
        let list = Claim(list); // closes it
        let mut p = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list.0, &mut p).is_ok();
        while more {
            let name = String::from_utf16_lossy(p.szExeFile.split(|c| *c == 0).next().unwrap_or_default());
            all.push(Process { id: p.th32ProcessID, parent: p.th32ParentProcessID, name });
            more = Process32NextW(list.0, &mut p).is_ok();
        }
    }
    all
}

/// Whether a program of this name runs.
pub fn runs(name: &str) -> bool {
    processes().iter().any(|p| p.name.eq_ignore_ascii_case(name))
}

/// The file of a program that runs, unless it belongs to somebody else.
pub fn program_of(id: u32) -> Option<PathBuf> {
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    unsafe {
        let process = Claim(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?); // closes it
        let (mut path, mut size) = ([0u16; 1024], 1024u32);
        QueryFullProcessImageNameW(process.0, PROCESS_NAME_WIN32, windows::core::PWSTR(path.as_mut_ptr()), &mut size).ok()?;
        Some(std::ffi::OsString::from_wide(&path[..size as usize]).into())
    }
}

/// A text of the registry, "" for the nameless one of a key.
fn registry_text(key: HKEY, name: &HSTRING) -> Option<String> {
    let (mut text, mut size) = ([0u16; 1024], 2048u32);
    let read = unsafe { RegGetValueW(key, None, name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    read.is_ok().then(|| String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default()))
}

fn open_key(root: HKEY, path: &str, view: REG_SAM_FLAGS) -> Option<HKEY> {
    let mut key = HKEY::default();
    unsafe { RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_READ | view, &mut key) }.is_ok().then_some(key)
}

/// Where Windows' list of programs says that they are: the folders of all that are installed.
pub fn installed() -> Vec<PathBuf> {
    let mut found = vec![];
    for (root, view) in [(HKEY_LOCAL_MACHINE, KEY_WOW64_64KEY), (HKEY_LOCAL_MACHINE, KEY_WOW64_32KEY), (HKEY_CURRENT_USER, KEY_WOW64_64KEY)] {
        let Some(list) = open_key(root, "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Uninstall", view) else { continue };
        let mut name = [0u16; 260];
        for i in 0.. {
            if unsafe { RegEnumKeyW(list, i, Some(&mut name)) }.is_err() {
                break;
            }
            let mut one = HKEY::default();
            if unsafe { RegOpenKeyExW(list, PCWSTR(name.as_ptr()), None, KEY_READ | view, &mut one) }.is_ok() {
                found.extend(registry_text(one, &HSTRING::from("InstallLocation")).map(|t| PathBuf::from(t.trim_matches('"'))));
                let _ = unsafe { RegCloseKey(one) };
            }
        }
        let _ = unsafe { RegCloseKey(list) };
    }
    found.retain(|p| p.is_absolute());
    found
}

/// As its maker calls it.
pub fn processor_name() -> Option<String> {
    let key = open_key(HKEY_LOCAL_MACHINE, "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0", KEY_WOW64_64KEY)?;
    let text = registry_text(key, &HSTRING::from("ProcessorNameString"));
    let _ = unsafe { RegCloseKey(key) };
    text.map(|t| t.trim().into())
}

/// Where Windows starts a program from when only its name is typed.
pub fn app_path(program: &str) -> Option<PathBuf> {
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
        let key = open_key(root, &format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{program}"), KEY_WOW64_64KEY)?;
        let text = registry_text(key, &HSTRING::new());
        let _ = unsafe { RegCloseKey(key) };
        text.map(|t| t.trim_matches('"').into())
    })
}

/// Opens a page of ours in the user's browser, in front of the game. Takes a moment: never on the game's thread.
pub fn browse(url: &str) -> std::io::Result<()> {
    use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};
    const SHOWN: i32 = 1;
    // Windows lets only the program in front, which the game is, say who may come in front of it
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let explorer = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into())).join("explorer.exe");
    through_the_shell(Path::new(url), "", Path::new(""), SHOWN).or_else(|_| by_ourselves(&explorer, url, Path::new("C:\\")))
}

/// Starts a program as if the user had opened it in Explorer: Explorer is its parent, not this program. A
/// launcher that takes everything the game started for a part of the game, by its job, its children or the
/// handles they hold, would otherwise show the game as running for as long as OpenRGB runs. Minimised and
/// without taking the keyboard from the game.
pub fn launch(exe: &Path, arguments: &str, folder: &Path) -> std::io::Result<()> {
    if !exe.is_file() {
        return Err(std::io::ErrorKind::NotFound.into()); // the shell would tell the user in a window of its own
    }
    const MINIMISED_NOT_ACTIVE: i32 = 7;
    through_the_shell(exe, arguments, folder, MINIMISED_NOT_ACTIVE).or_else(|_| by_ourselves(exe, arguments, folder))
}

/// Asks the desktop's own shell to open the program or page (Raymond Chen, "How can I launch an unelevated process
/// from my elevated process").
fn through_the_shell(what: &Path, arguments: &str, folder: &Path, show: i32) -> windows::core::Result<()> {
    use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider};
    use windows::Win32::System::Variant::VARIANT;
    use windows::Win32::UI::Shell::{IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows};
    use windows::core::{BSTR, Interface};
    let text = |t: &str| VARIANT::from(BSTR::from(t));
    unsafe {
        let ours = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let done = (|| {
            let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let mut handle = 0;
            let desktop = windows.FindWindowSW(&VARIANT::from(0), &VARIANT::default(), SWC_DESKTOP, &mut handle, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            let view: IShellFolderViewDual = browser.QueryActiveShellView()?.GetItemObject::<IDispatch>(SVGIO_BACKGROUND)?.cast()?;
            let shell: IShellDispatch2 = view.Application()?.cast()?;
            shell.ShellExecute(&BSTR::from(what.to_string_lossy().as_ref()), &text(arguments), &text(&folder.to_string_lossy()), &text("open"), &VARIANT::from(show))
        })();
        if ours {
            CoUninitialize();
        }
        done
    }
}

/// Without a desktop shell: at least none of this program's open handles, and outside its job where
/// Windows allows it.
fn by_ourselves(exe: &Path, arguments: &str, folder: &Path) -> std::io::Result<()> {
    use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateProcessW, PROCESS_INFORMATION, STARTUPINFOW};
    use windows::core::PWSTR;
    let line: Vec<u16> = format!("\"{}\" {arguments}", exe.display()).encode_utf16().chain([0]).collect();
    let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut failed = None;
    // A job that does not let its programs go refuses the first try
    for flags in [CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW | CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW] {
        let (mut line, mut made) = (line.clone(), PROCESS_INFORMATION::default());
        match unsafe { CreateProcessW(&HSTRING::from(exe), Some(PWSTR(line.as_mut_ptr())), None, None, false, flags, None, &HSTRING::from(folder), &start, &mut made) } {
            Ok(()) => {
                unsafe {
                    let _ = CloseHandle(made.hThread);
                    let _ = CloseHandle(made.hProcess);
                }
                return Ok(());
            }
            Err(why) => failed = Some(std::io::Error::other(why)),
        }
    }
    Err(failed.unwrap_or_else(|| std::io::ErrorKind::Other.into()))
}

/// The addresses of this computer in its networks.
pub fn addresses() -> Vec<std::net::Ipv4Addr> {
    use std::net::ToSocketAddrs;
    let name = std::env::var("COMPUTERNAME").unwrap_or_default();
    let all = (name.as_str(), 0).to_socket_addrs().into_iter().flatten();
    all.filter_map(|a| if let std::net::IpAddr::V4(ip) = a.ip() { Some(ip) } else { None }).filter(|ip| !ip.is_loopback()).collect()
}
