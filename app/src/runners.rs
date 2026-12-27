//! Where the game's runners are, and the plugin in them.
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::{fs, io};

use serde_json::{Value, json};
use vice_lights_engine::config::{INI, Store, change, own_folder, texts};
use vice_lights_engine::web::Program;
use vice_lights_engine::{lock, openrgb};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};
use windows::core::w;

pub const PLUGIN: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/ViceLights.asi"));
pub const ICUE: &[u8] = include_bytes!("../../vendor/icue/iCUESDK.x64_2019.dll");
const ICUE_LICENSE: &[u8] = include_bytes!("../../vendor/icue/LICENSE.txt");
/// What this mod was before it became a plugin. They would only ask the game a second time.
const FORMER: [&str; 3] = ["vice-lights.luau", "keyboard-rgb.luau", "room-lights.luau"];

pub struct Runner {
    pub folder: PathBuf,
    name: &'static str,
    /// The folder a loader reads plugins from: VISE's, or ViceHook's when only that is there.
    target: PathBuf,
}

fn runner(path: &Path) -> Option<Runner> {
    // larp keeps its engine in `bin`
    [path.to_path_buf(), path.join("bin")].into_iter().find_map(|folder| {
        let (vise, hook) = (folder.join("vise_core.dll").is_file(), folder.join("mods/ViceHook.dll").is_file());
        let target = folder.join(if vise { "plugins" } else { "mods" });
        let name = [("vodka.exe", "VODKA"), ("vodka-continued.exe", "Vodka Continued"), ("larp.exe", "larp")].into_iter().find(|n| folder.join(n.0).is_file()).map_or("GTA VI", |n| n.1);
        (vise || hook).then_some(Runner { folder, name, target })
    })
}

/// Places a runner may be in. Only looked at, never searched deeply.
fn candidates(data: &Value) -> Vec<PathBuf> {
    let mut places: Vec<PathBuf> = texts(&data["game_folders"]).map(PathBuf::from).collect();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        places.extend(["VODKA", "vodka-continued", "CNF-Larp-Community", "larp", "victory"].map(|d| local.join(d)));
        let sources = fs::read_dir(local.join("AmericasLauncher/sources"));
        places.extend(sources.into_iter().flatten().flatten().map(|d| d.path().join("target/release")));
    }
    // VODKA's own launcher knows where the runner is
    if let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) {
        let text = fs::read_to_string(roaming.join("app.skuza.vodka/launcher-config.json")).unwrap_or_default();
        let saved: Value = serde_json::from_str(&text).unwrap_or_default();
        places.extend(saved["paths"]["larpExe"].as_str().and_then(|p| Some(Path::new(p).parent()?.to_path_buf())));
    }
    let (mut buffer, mut size) = ([0u16; 1024], 2048u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\VODKA"), w!("InstallDir"), RRF_RT_REG_SZ, None, Some(buffer.as_mut_ptr().cast()), Some(&mut size)) };
    if read.is_ok() {
        places.push(String::from_utf16_lossy(buffer.split(|c| *c == 0).next().unwrap_or_default()).into());
    }
    if let Some(own) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        places.extend(own.ancestors().take(3).map(Path::to_path_buf)); // the program lies in or below a runner's folder
    }
    places
}

/// Every runner with a loader. With VICE_LIGHTS_HOME set, as for tests, only those the user added.
pub fn find(data: &Value) -> Vec<Runner> {
    let mut found: Vec<Runner> = vec![];
    let alone = std::env::var_os("VICE_LIGHTS_HOME").is_some();
    let places = if alone { texts(&data["game_folders"]).map(PathBuf::from).collect() } else { candidates(data) };
    for r in places.iter().filter(|p| p.is_absolute()).filter_map(|p| runner(p)) {
        if !found.iter().any(|f| f.folder.to_string_lossy().eq_ignore_ascii_case(&r.folder.to_string_lossy())) {
            found.push(r);
        }
    }
    found
}

/// What the settings page can do here and not in the game.
#[derive(Default)]
pub struct Runners(Mutex<Vec<Runner>>);

impl Program for Runners {
    fn look(&self, data: &Value) -> Vec<PathBuf> {
        let found = find(data);
        let inis = found.iter().flat_map(Runner::inis).collect();
        *lock(&self.0) = found;
        inis
    }

    fn runners(&self) -> Vec<Value> {
        lock(&self.0).iter().map(Runner::state).collect()
    }

    fn act(&self, name: &str, body: &Value, store: &Store) -> Result<(), String> {
        let folder = body["folder"].as_str().unwrap_or_default();
        let on_folder = |f: fn(&Runner) -> Result<(), String>| lock(&self.0).iter().find(|r| r.folder.to_string_lossy() == folder).map_or(Err("Unknown folder.".into()), f);
        match name {
            "install" => on_folder(Runner::install),
            "uninstall" => on_folder(Runner::uninstall),
            "add_folder" => {
                let new = at(folder)?;
                let mut all: Vec<Value> = store.get()["game_folders"].as_array().cloned().unwrap_or_default();
                all.push(json!(new.folder));
                store.update(&change(&["game_folders"], all))
            }
            // The page cannot name a program to start, only ask for the window in which the user picks it
            "openrgb_pick" => match pick_program("OpenRGB", "OpenRGB.exe") {
                Some(exe) if !exe.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("openrgb")) => Err("This is not OpenRGB. Its program is called OpenRGB.exe.".into()),
                Some(exe) => store.update(&json!({"openrgb_exe": exe})),
                None => Ok(()),
            },
            "openrgb_download" => store.update(&json!({"openrgb_exe": openrgb::download(&own_folder().join("OpenRGB"))?})), // the engine starts it now
            _ => Err("Unknown action.".into()),
        }
    }
}

/// The runner in a folder the user typed.
pub fn at(text: &str) -> Result<Runner, String> {
    runner(Path::new(text.trim().trim_matches('"'))).ok_or("Neither VISE nor ViceHook is installed there. Choose the folder with the runner's .exe.".into())
}

impl Runner {
    /// The folders that hold a copy of the plugin.
    fn copies(&self) -> Vec<PathBuf> {
        ["plugins", "mods"].iter().map(|d| self.folder.join(d)).filter(|d| d.join("ViceLights.asi").is_file()).collect()
    }

    pub fn inis(&self) -> Vec<PathBuf> {
        self.copies().iter().map(|d| d.join("ViceLights.ini")).collect()
    }

    fn former(&self) -> Vec<&'static str> {
        FORMER.into_iter().filter(|f| self.folder.join("scripts").join(f).is_file()).collect()
    }

    pub fn state(&self) -> Value {
        let copies = self.copies();
        // One copy, where it belongs: a second one makes two loaders start the plugin
        let current = copies == [self.target.clone()] && fs::read(self.target.join("ViceLights.asi")).is_ok_and(|b| b == PLUGIN);
        json!({"folder": self.folder, "name": self.name, "installed": !copies.is_empty(), "current": current, "former": self.former()})
    }

    pub fn install(&self) -> Result<(), String> {
        if PLUGIN.is_empty() {
            return Err("This build of the program does not contain the plugin.".into());
        }
        put(&self.target).map_err(|e| said(&e))?;
        self.leave_one()?;
        let (scripts, kept) = (self.folder.join("scripts"), self.folder.join("scripts/.vice-lights-backup"));
        for old in self.former() {
            fs::create_dir_all(&kept).and_then(|()| fs::rename(scripts.join(old), kept.join(old))).map_err(|e| said(&e))?;
        }
        Ok(())
    }

    /// Takes out a copy beside the one in `target`, with its .ini: the same lines are in the one that stays.
    fn leave_one(&self) -> Result<(), String> {
        for folder in self.copies().into_iter().filter(|f| *f != self.target) {
            take_out(&folder).map_err(|e| said(&e))?;
            let _ = fs::remove_file(folder.join("ViceLights.ini"));
        }
        Ok(())
    }

    /// The .ini stays: it is the user's.
    pub fn uninstall(&self) -> Result<(), String> {
        self.copies().iter().try_for_each(|folder| take_out(folder).map_err(|e| said(&e)))
    }
}

/// Removes what `put` wrote, but for the .ini.
fn take_out(folder: &Path) -> io::Result<()> {
    fs::remove_file(folder.join("ViceLights.asi"))?;
    for file in ["iCUESDK.x64_2019.dll", "LICENSE-iCUE-SDK.txt"] {
        let _ = fs::remove_file(folder.join("ViceLights").join(file));
    }
    let _ = fs::remove_dir(folder.join("ViceLights")); // only when empty
    Ok(())
}

/// Leaves a file alone that is as it should be: a running game may hold it, though it lets the plugin be replaced.
fn write(file: PathBuf, content: &[u8]) -> io::Result<()> {
    if fs::read(&file).is_ok_and(|old| old == content) { Ok(()) } else { fs::write(file, content) }
}

fn put(folder: &Path) -> io::Result<()> {
    let own = folder.join("ViceLights");
    fs::create_dir_all(&own)?;
    // The plugin first: while the game runs it is in use, and nothing else is changed then.
    write(folder.join("ViceLights.asi"), PLUGIN)?;
    write(own.join("iCUESDK.x64_2019.dll"), ICUE)?;
    write(own.join("LICENSE-iCUE-SDK.txt"), ICUE_LICENSE)?;
    let ini = folder.join("ViceLights.ini");
    if ini.is_file() { Ok(()) } else { fs::write(ini, INI) }
}

fn said(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(32 | 33) => "The game is running and uses the plugin. Close the game first.".into(), // in use by another program
        _ => format!("The plugin could not be changed ({e})."),
    }
}

/// Windows' own window to choose a file. None when the user closed it.
pub fn pick_program(title: &str, usual: &str) -> Option<PathBuf> {
    use windows::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_HIDEREADONLY, OFN_NOCHANGEDIR, OPENFILENAMEW};
    use windows::core::{HSTRING, PCWSTR, PWSTR, w};
    let filter: Vec<u16> = format!("{usual}\0{usual}\0*.exe\0*.exe\0\0").encode_utf16().collect();
    let (title, mut file) = (HSTRING::from(title), [0u16; 1024]);
    let mut ask = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: unsafe { windows::Win32::UI::WindowsAndMessaging::FindWindowW(None, w!("Vice Lights")) }.unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(file.as_mut_ptr()),
        nMaxFile: file.len() as u32,
        lpstrTitle: PCWSTR(title.as_ptr()),
        Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    let chosen = unsafe { GetOpenFileNameW(&mut ask) }.as_bool();
    let end = file.iter().position(|c| *c == 0)?;
    chosen.then(|| String::from_utf16_lossy(&file[..end]).into())
}

#[cfg(test)]
mod tests {
    use std::os::windows::fs::OpenOptionsExt;

    use super::*;

    #[test]
    fn goes_where_the_loader_reads_and_keeps_what_it_replaces() {
        let dir = std::env::temp_dir().join(format!("vice-lights-runner-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("scripts")).unwrap();
        fs::create_dir_all(dir.join("mods")).unwrap();
        fs::write(dir.join("vodka.exe"), "MZ").unwrap();
        assert!(at(dir.to_str().unwrap()).is_err());
        fs::write(dir.join("mods/ViceHook.dll"), "MZ").unwrap();
        assert!(at(&format!(" \"{}\" ", dir.display())).unwrap().target.ends_with("mods"));
        fs::write(dir.join("vise_core.dll"), "MZ").unwrap();
        fs::write(dir.join("scripts/vice-lights.luau"), "-- old").unwrap();
        let r = at(dir.to_str().unwrap()).unwrap();
        assert!(r.target.ends_with("plugins"));
        assert_eq!((&r.state()["name"], &r.state()["installed"], &r.state()["former"]), (&json!("VODKA"), &json!(false), &json!(["vice-lights.luau"])));
        put(&r.target).unwrap();
        fs::write(dir.join("plugins/ViceLights.ini"), "calm = true").unwrap();
        // As in a running game that lets the plugin be replaced, but holds iCUE's library
        fs::write(dir.join("plugins/ViceLights.asi"), "old").unwrap();
        let library = dir.join("plugins/ViceLights/iCUESDK.x64_2019.dll");
        let held = fs::OpenOptions::new().read(true).share_mode(1).open(&library).unwrap();
        assert_eq!(fs::write(&library, ICUE).unwrap_err().raw_os_error(), Some(32));
        put(&r.target).unwrap();
        drop(held);
        assert_eq!(fs::read_to_string(dir.join("plugins/ViceLights.ini")).unwrap(), "calm = true"); // the user's
        assert_eq!((&r.state()["installed"], &r.state()["current"]), (&json!(true), &json!(true)));
        // A second copy from an earlier version, for the other loader: it goes, with its .ini
        put(&dir.join("mods")).unwrap();
        assert_eq!((r.copies().len(), &r.state()["current"]), (2, &json!(false)));
        r.leave_one().unwrap();
        assert!(!dir.join("mods/ViceLights.asi").exists() && !dir.join("mods/ViceLights").exists() && !dir.join("mods/ViceLights.ini").exists() && dir.join("mods/ViceHook.dll").exists());
        assert_eq!((r.copies(), &r.state()["current"]), (vec![dir.join("plugins")], &json!(true)));
        if !PLUGIN.is_empty() {
            r.install().unwrap();
            assert_eq!(fs::read_to_string(dir.join("scripts/.vice-lights-backup/vice-lights.luau")).unwrap(), "-- old");
        }
        r.uninstall().unwrap();
        assert!(!dir.join("plugins/ViceLights.asi").exists() && !dir.join("plugins/ViceLights").exists() && dir.join("plugins/ViceLights.ini").exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
