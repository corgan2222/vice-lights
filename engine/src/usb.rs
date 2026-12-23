//! RGB hardware on USB, by its vendor. Says nothing about whether it can be controlled.
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPROPTYPE};
use windows::core::w;

pub struct Found {
    pub vendor: &'static str,
    pub name: String,
}

/// USB vendors whose devices usually have lights. The name is all this is used for.
const VENDORS: [(&str, &str); 17] = [
    ("1B1C", "Corsair"), ("1532", "Razer"), ("046D", "Logitech"), ("1038", "SteelSeries"), ("0B05", "ASUS"), ("1462", "MSI"),
    ("1044", "Gigabyte"), ("26CE", "ASRock"), ("1E71", "NZXT"), ("2516", "Cooler Master"), ("0951", "HyperX"), ("1E7D", "Roccat"),
    ("31E3", "Wooting"), ("0CF2", "Lian Li"), ("264A", "Thermaltake"), ("3842", "EVGA"), ("3434", "Keychron"),
];
const PLAIN: [&str; 6] = ["webcam", "camera", "receiver", "audio", "hub", "bluetooth"];

pub fn devices() -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    for (id, name) in all() {
        let id = id.to_uppercase();
        let vendor = VENDORS.iter().find(|v| id.starts_with(&format!("USB\\VID_{}", v.0))).map(|v| v.1);
        let plain = PLAIN.iter().any(|p| name.to_lowercase().contains(p));
        if let Some(vendor) = vendor.filter(|_| !plain && !id.contains("&MI_") && !name.is_empty())
            && !out.iter().any(|f| f.vendor == vendor && f.name == name)
        {
            out.push(Found { vendor, name });
        }
    }
    out
}

/// Every USB device as its id and the name it gives itself ("K95 RGB PLATINUM"); Windows' own is only
/// "USB Composite Device".
fn all() -> Vec<(String, String)> {
    let mut out = vec![];
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, w!("USB"), None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return out };
        for index in 0.. {
            let mut info = SP_DEVINFO_DATA { cbSize: size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut info).is_err() {
                break;
            }
            let text = |s: &[u16]| String::from_utf16_lossy(s.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string();
            let (mut id, mut name, mut kind) = ([0u16; 512], [0u8; 1024], DEVPROPTYPE::default());
            if SetupDiGetDeviceInstanceIdW(set, &info, Some(&mut id), None).is_ok() {
                let _ = SetupDiGetDevicePropertyW(set, &info, &DEVPKEY_Device_BusReportedDeviceDesc, &mut kind, Some(&mut name), None, 0);
                let name: Vec<u16> = name.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
                out.push((text(&id), text(&name)));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}
