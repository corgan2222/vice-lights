//! Packs the plugin into the program. tools/build.ps1 builds it first and names it in VICE_LIGHTS_PLUGIN;
//! without that the program still builds, for tests, and says so when asked to install.
use std::{env, fs, path::Path};

fn main() {
    println!("cargo:rerun-if-env-changed=VICE_LIGHTS_PLUGIN");
    println!("cargo:rerun-if-changed=icon.ico");
    let plugin = env::var("VICE_LIGHTS_PLUGIN").ok();
    let data = plugin.map(|p| {
        println!("cargo:rerun-if-changed={p}");
        fs::read(&p).unwrap_or_else(|e| panic!("{p}: {e}"))
    });
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("ViceLights.asi"), data.unwrap_or_default()).unwrap();
    if env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut resource = winresource::WindowsResource::new();
        if Path::new("icon.ico").is_file() {
            resource.set_icon("icon.ico");
        }
        resource.set("ProductName", "Vice Lights").set("FileDescription", "Vice Lights");
        resource.compile().expect("the program's icon and version");
    }
}
