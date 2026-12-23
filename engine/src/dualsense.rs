//! The light bar and the five small lights of a PS5 controller, on USB or Bluetooth. Only those are
//! claimed: rumble and triggers stay the game's. The controller may come and go.
use vice_lights_core::effects::{CLEAR, Led, Rgb, Rgba, mix};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, WriteFile};
use windows::core::PCWSTR;

use crate::rig::{self, Backend};

/// A controller has no "transparent"; a clear colour shows this blue and player 1.
const REST: Rgb = [0, 0, 64];
const REST_SMALL: u8 = 0b00100;
pub const ID: &str = "DualSense: DualSense";

struct Pad {
    handle: HANDLE,
    bluetooth: bool,
    size: usize,
}
unsafe impl Send for Pad {}

impl Drop for Pad {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.handle) };
    }
}

pub struct DualSense {
    pad: Option<Pad>,
    first: bool,
    sequence: u8,
    on: bool,
}

impl DualSense {
    /// `on`: its lights take part. Otherwise it is only listed.
    pub fn new(on: bool) -> Self {
        Self { pad: open(), first: true, sequence: 0, on }
    }
}

impl Backend for DualSense {
    fn name(&self) -> &'static str {
        "DualSense"
    }

    fn leds(&self) -> Vec<Led> {
        if !self.on {
            return vec![];
        }
        // the bar follows the bass
        [0.0, 0.0, 0.25, 0.5, 0.75, 1.0].map(|x| Led { x, y: 0.5, device: 0 }).to_vec()
    }

    fn describe(&self) -> Vec<rig::Device> {
        self.pad.iter().map(|p| rig::Device { name: "DualSense".into(), leds: 6, via: if p.bluetooth { "Bluetooth" } else { "USB" }, id: ID.into(), on: self.on, twin: false, sockets: vec![] }).collect()
    }

    fn show(&mut self, colors: &[Rgba]) -> bool {
        let (Some(pad), &[bar, ref small @ ..]) = (&self.pad, colors) else { return true };
        let (color, small) = lights(bar, small);
        self.sequence = (self.sequence + 1) % 16;
        let mut data = report(color, small, pad.bluetooth, self.sequence, std::mem::take(&mut self.first));
        data.resize(data.len().max(pad.size), 0);
        if unsafe { WriteFile(pad.handle, Some(&data), None, None) }.is_err() {
            self.pad = None; // unplugged or switched off
        }
        true
    }

    fn refresh(&mut self) -> bool {
        if self.pad.is_some() {
            return false;
        }
        (self.pad, self.first) = (open(), true);
        self.pad.is_some()
    }
}

impl Drop for DualSense {
    fn drop(&mut self) {
        if self.on {
            self.show(&[CLEAR; 6]);
        }
    }
}

fn lights(bar: Rgba, small: &[Rgba]) -> (Rgb, u8) {
    let [r, g, b, a] = bar;
    let lit = small.iter().enumerate().filter(|(_, c)| c[3] > 127 && c[..3].iter().any(|v| *v > 127)).fold(0, |bits, (i, _)| bits | 1 << i);
    let resting = a == 0 && small.iter().all(|c| c[3] == 0);
    (mix(REST, [r, g, b], f64::from(a) / 255.0), if resting { REST_SMALL } else { lit })
}

fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |c, _| (c >> 1) ^ (0xEDB8_8320 & (c & 1).wrapping_neg())))
}

/// The output report that sets the light bar and the five small lights, and nothing else.
fn report(color: Rgb, small: u8, bluetooth: bool, sequence: u8, first: bool) -> Vec<u8> {
    let mut common = [0u8; 47];
    common[1] = 0x04 | 0x10; // only the light bar and the small lights are meant
    if first {
        (common[38], common[41]) = (0x02, 0x02); // end the blue animation a controller plays after it connects
    }
    common[43] = small | 0x20; // 0x20: at once, without fading
    common[44..].copy_from_slice(&color);
    if !bluetooth {
        return [&[0x02], &common[..]].concat();
    }
    let body = [&[0xA2, 0x31, sequence << 4, 0x10], &common[..], &[0; 24]].concat();
    [&body[1..], &crc32(&body).to_le_bytes()].concat()
}

/// The first DualSense or DualSense Edge.
fn open() -> Option<Pad> {
    paths().into_iter().find_map(|path| {
        let name = String::from_utf16_lossy(&path).to_lowercase();
        let ours = name.contains("054c") && ["pid&0ce6", "pid_0ce6", "pid&0df2", "pid_0df2"].iter().any(|p| name.contains(p));
        if !ours {
            return None;
        }
        unsafe {
            // Others may read and write it too.
            let handle = CreateFileW(PCWSTR(path.as_ptr()), GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
            let mut pad = Pad { handle, bluetooth: false, size: 0 };
            let (mut parsed, mut caps) = (PHIDP_PREPARSED_DATA::default(), HIDP_CAPS::default());
            if !HidD_GetPreparsedData(handle, &mut parsed) {
                return None;
            }
            let read = HidP_GetCaps(parsed, &mut caps);
            let _ = HidD_FreePreparsedData(parsed);
            (pad.bluetooth, pad.size) = (caps.InputReportByteLength > 64, caps.OutputReportByteLength.into());
            read.is_ok().then_some(pad)
        }
    })
}

/// Every HID device's path, ending in 0.
fn paths() -> Vec<Vec<u16>> {
    let mut out = vec![];
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(Some(&guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return out };
        for index in 0..256 {
            let mut entry = SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut entry).is_err() {
                break;
            }
            let mut needed = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &entry, None, 0, Some(&mut needed), None);
            // u32s: the structure starts with one
            let mut buffer = vec![0u32; (needed as usize).div_ceil(4) + 1];
            let detail: *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W = buffer.as_mut_ptr().cast();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(set, &entry, Some(detail), needed, None, None).is_ok() {
                let bytes: Vec<u8> = buffer.iter().flat_map(|n| n.to_le_bytes()).skip(4).collect();
                let mut path: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
                path.push(0);
                out.push(path);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_controller_gets_its_lights_and_nothing_else() {
        let usb = report([1, 2, 3], 0b00101, false, 0, false);
        assert_eq!((usb.len(), &usb[..3], usb[44], &usb[45..]), (48, &[2, 0, 0x14][..], 0x25, &[1, 2, 3][..]));
        let air = report([1, 2, 3], 0, true, 3, false);
        assert_eq!((air.len(), air[0], air[1], air[3], &air[47..50]), (78, 0x31, 0x30, 0, &[1, 2, 3][..]));
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(&[&[0xA2], &air[..74]].concat()).to_le_bytes(), air[74..]);
    }

    #[test]
    fn bass_on_the_bar_and_bands_on_the_small_lights() {
        let (loud, quiet) = ([255, 0, 0, 255], [20, 0, 0, 255]);
        assert_eq!(lights(loud, &[loud, quiet, loud, quiet, quiet]), ([255, 0, 0], 0b00101));
        assert_eq!(lights(CLEAR, &[CLEAR; 5]), (REST, REST_SMALL));
    }
}
