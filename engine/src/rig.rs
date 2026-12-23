//! Every light of the PC that can be reached, as one row of lights.
use serde_json::{Value, json};
use vice_lights_core::effects::{CLEAR, Led, Leds, Rgba};

use crate::{chroma::{self, Chroma}, dualsense::DualSense, icue::ICue, openrgb::OpenRgb};

#[derive(Clone)]
pub struct Device {
    pub name: String,
    pub leds: usize,
    pub via: &'static str,
    /// How the settings name it: the way, its name, and a number when there are several alike.
    pub id: String,
    /// Whether its lights take part.
    pub on: bool,
    /// Another way reaches it too, and that one is used unless the user wants this one.
    pub twin: bool,
    /// Sockets whose number of lights only the user knows: name, lights now, most possible.
    pub sockets: Vec<(String, usize, usize)>,
}

/// Which devices the user wants, and which another way has already.
#[derive(Default)]
pub struct Choice {
    skip: Vec<String>,
    off: Vec<String>,
    also: Vec<String>,
    /// By device: the lights on each of its sockets.
    pub sockets: Value,
    pub taken: Vec<String>,
}

/// A device's name without its maker, to know it again through another way.
fn plain(name: &str) -> String {
    let name = name.to_lowercase();
    let words = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !["corsair", "sony", "rgb"].contains(w));
    words.collect::<Vec<_>>().join(" ")
}

impl Choice {
    pub fn of(devices: &Value) -> Self {
        let list = |key: &str| devices[key].as_array().into_iter().flatten().filter_map(|s| s.as_str()).map(str::to_owned).collect::<Vec<_>>();
        Self { skip: list("skip").iter().map(|s| s.to_lowercase()).collect(), off: list("off"), also: list("also"), sockets: devices["sockets"].clone(), taken: vec![] }
    }

    pub fn id(via: &str, name: &str, known: &[Device]) -> String {
        match known.iter().filter(|d| d.name == name).count() {
            0 => format!("{via}: {name}"),
            same => format!("{via}: {name} #{}", same + 1),
        }
    }

    /// Describes a device that was found; `known` are those of the same way before it. None: the user does not
    /// want it listed at all.
    pub fn device(&self, via: &'static str, name: String, leds: usize, known: &[Device]) -> Option<Device> {
        if self.skip.iter().any(|s| !s.is_empty() && name.to_lowercase().contains(s)) {
            return None;
        }
        let id = Self::id(via, &name, known);
        let own = plain(&name);
        // The others come first, so only OpenRGB gives way. Chroma knows its devices by their kind only, so with
        // it all of Razer's are left to it.
        let razer = |name: &str| name.to_lowercase().starts_with("razer ");
        let same = |t: &String| razer(t) == razer(&name) && (razer(t) || plain(t).contains(&own) || own.contains(&plain(t)));
        let twin = via == "OpenRGB" && !own.is_empty() && self.taken.iter().any(same);
        let on = !self.off.contains(&id) && (!twin || self.also.contains(&id));
        Some(Device { name, leds, via, id, on, twin, sockets: vec![] })
    }
}

/// One way to reach lights. Dropping it gives them back their own colours.
pub trait Backend: Send {
    fn name(&self) -> &'static str;
    /// The lights that take part, with devices counted from 0.
    fn leds(&self) -> Vec<Led>;
    /// Every device it reaches, also those switched off.
    fn describe(&self) -> Vec<Device>;
    /// One colour for each light. False when the way is lost.
    fn show(&mut self, colors: &[Rgba]) -> bool;
    /// Whether it must be connected anew, although nothing failed yet.
    fn lost(&mut self) -> bool {
        false
    }
    /// Whether a device that comes and goes by itself was found just now.
    fn refresh(&mut self) -> bool {
        false
    }
}

pub const WAYS: [(&str, &str); 4] = [("icue", "iCUE"), ("chroma", "Chroma"), ("openrgb", "OpenRGB"), ("dualsense", "DualSense")];

/// Connects one of `WAYS`. Takes seconds when the other side does not answer.
pub fn connect(way: &str, devices: &Value, choice: &Choice, stop: &dyn Fn() -> bool) -> Result<Box<dyn Backend>, String> {
    Ok(match way {
        "icue" => Box::new(ICue::connect(choice, stop)?),
        "chroma" => Box::new(Chroma::connect(chroma::URL, choice)?),
        "openrgb" => {
            let host = devices["openrgb_host"].as_str().unwrap_or("127.0.0.1");
            Box::new(OpenRgb::connect(host, devices["openrgb_port"].as_u64().unwrap_or(6742) as u16, choice)?)
        }
        _ => Box::new(DualSense::new(!choice.off.contains(&crate::dualsense::ID.to_string()))),
    })
}

#[derive(Default)]
pub struct Rig {
    backends: Vec<Box<dyn Backend>>,
    pub leds: Leds,
    pub problems: serde_json::Map<String, Value>,
}

impl Rig {
    /// Lets go of one way.
    pub fn drop_way(&mut self, name: &str) {
        self.backends.retain(|b| b.name() != name);
        self.count();
    }

    pub fn has(&self, name: &str) -> bool {
        self.backends.iter().any(|b| b.name() == name)
    }

    pub fn add(&mut self, name: &str, found: Result<Box<dyn Backend>, String>) {
        match found {
            Ok(backend) => {
                self.problems.remove(name);
                self.backends.push(backend);
                self.count();
            }
            Err(why) => {
                self.problems.insert(name.into(), why.into());
            }
        }
    }

    fn count(&mut self) {
        let mut all: Vec<Led> = vec![];
        for backend in &self.backends {
            let first = all.last().map_or(0, |l| l.device + 1);
            all.extend(backend.leds().into_iter().map(|l| Led { device: l.device + first, ..l }));
        }
        self.leds = Leds::new(all);
    }

    /// False when one of the ways was lost; the lights are counted anew then.
    pub fn show(&mut self, colors: &[Rgba]) -> bool {
        let (mut rest, before) = (colors, self.backends.len());
        let problems = &mut self.problems;
        self.backends.retain_mut(|b| {
            let (own, others) = rest.split_at(b.leds().len().min(rest.len()));
            rest = others;
            let ok = b.show(own);
            if !ok {
                problems.insert(b.name().into(), "The connection was lost. Looking again.".into());
            }
            ok
        });
        let ok = self.backends.len() == before;
        if !ok {
            self.count();
        }
        ok
    }

    /// Lets go of ways that must be connected anew. Whether there was one.
    pub fn drop_lost(&mut self) -> bool {
        let before = self.backends.len();
        self.backends.retain_mut(|b| !b.lost());
        let lost = self.backends.len() < before;
        if lost {
            self.count();
        }
        lost
    }

    pub fn refresh(&mut self) -> bool {
        self.backends.iter_mut().fold(false, |found, b| b.refresh() || found)
    }

    /// The number its lights have, for a device that takes part.
    pub fn number(&self, id: &str) -> Option<usize> {
        let mut first = 0; // counted as in `count`: a controller that is not there keeps its place
        for backend in &self.backends {
            if let Some(at) = backend.describe().iter().filter(|d| d.on && d.leds > 0).position(|d| d.id == id) {
                return Some(first + at);
            }
            first += backend.leds().last().map_or(0, |l| l.device + 1);
        }
        None
    }

    pub fn describe(&self) -> Vec<Device> {
        self.backends.iter().flat_map(|b| b.describe()).collect()
    }

    /// One colour for each device of `describe`, null where its own lighting shows.
    pub fn swatches(&self, colors: &[Rgba]) -> Value {
        let (mut out, mut start) = (vec![], 0);
        for backend in &self.backends {
            let mut at = start;
            for device in backend.describe() {
                let leds = if device.on { device.leds } else { 0 };
                let part = colors.get(at..at + leds).unwrap_or_default();
                at += leds;
                let lit: Vec<&Rgba> = part.iter().filter(|c| c[3] > 0).collect();
                out.push(match lit.len() {
                    0 => Value::Null,
                    n => (0..3).map(|i| (lit.iter().map(|c| f64::from(c[i]) * f64::from(c[3]) / 255.0).sum::<f64>() / n as f64).round() as u8).collect(),
                });
            }
            start += backend.leds().len();
        }
        out.into()
    }

    /// What the settings page shows: what is controlled, and what was found on USB but cannot be reached yet.
    pub fn report(&self, usb: &[crate::usb::Found]) -> Value {
        let controlled = self.describe();
        let names = controlled.iter().map(|d| d.name.to_lowercase()).collect::<Vec<_>>().join(" ");
        let found: Vec<Value> = usb
            .iter()
            // reached, or OpenRGB has seen it and decided
            .filter(|d| !(self.has("OpenRGB") || (d.vendor == "Corsair" && self.has("iCUE")) || names.contains(&d.vendor.to_lowercase())))
            .map(|d| json!({"vendor": d.vendor, "name": d.name, "hint": if d.vendor == "Corsair" { "icue" } else { "openrgb" }}))
            .collect();
        let controlled: Vec<Value> = controlled.iter().map(|d| json!({"name": d.name, "leds": d.leds, "via": d.via, "id": d.id, "on": d.on, "twin": d.twin,
            "sockets": d.sockets.iter().map(|(name, now, most)| json!([name, now, most])).collect::<Vec<_>>()})).collect();
        json!({"controlled": controlled, "found": found, "problems": self.problems})
    }

    pub fn clear(&mut self) {
        self.show(&vec![CLEAR; self.leds.len()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(usize, Vec<usize>, bool);
    impl Backend for Fake {
        fn name(&self) -> &'static str {
            ["iCUE", "OpenRGB"][self.0]
        }
        fn leds(&self) -> Vec<Led> {
            vec![Led { x: 0.0, y: 0.0, device: 0 }; 4]
        }
        fn describe(&self) -> Vec<Device> {
            self.1.iter().map(|&leds| Device { name: "K100 RGB".into(), leds, via: "iCUE", id: format!("fake {leds}"), on: true, twin: false, sockets: vec![] }).collect()
        }
        fn show(&mut self, colors: &[Rgba]) -> bool {
            assert_eq!(colors.len(), 4);
            self.2
        }
    }

    #[test]
    fn every_device_gets_one_colour_for_the_page() {
        let mut rig = Rig::default();
        rig.add("iCUE", Ok(Box::new(Fake(0, vec![], true)))); // a controller that is not there keeps its lights in the row
        rig.add("OpenRGB", Ok(Box::new(Fake(1, vec![3, 1], false))));
        let red = [200, 0, 0, 255];
        assert_eq!(rig.swatches(&[red, red, red, red, red, CLEAR, red, CLEAR]), json!([[200, 0, 0], null]));
        assert_eq!((rig.number("nobody"), rig.number("fake 3")), (None, Some(1)));
        assert!(!rig.show(&[red; 8]) && !rig.has("OpenRGB") && rig.has("iCUE") && rig.leds.len() == 4);
    }

    #[test]
    fn a_device_two_ways_reach_is_used_once() {
        let mut choice = Choice::of(&json!({"off": ["iCUE: LIGHTING NODE CORE #2"], "also": ["OpenRGB: Corsair Commander Pro"], "skip": ["kone"]}));
        let mut icue: Vec<Device> = vec![];
        for name in ["K95 RGB PLATINUM", "LIGHTING NODE CORE", "Commander PRO", "LIGHTING NODE CORE"] {
            icue.push(choice.device("iCUE", name.into(), 9, &icue).unwrap());
        }
        assert_eq!(icue.iter().map(|d| d.on).collect::<Vec<_>>(), [true, true, true, false]);
        choice.taken = icue.iter().filter(|d| d.on).map(|d| d.name.clone()).chain(["DualSense".into()]).collect();
        let on = |name: &str| choice.device("OpenRGB", name.into(), 9, &[]).map(|d| (d.on, d.twin));
        assert_eq!(on("Corsair K95 RGB PLATINUM"), Some((false, true)));
        assert_eq!(on("Sony DualSense"), Some((false, true)));
        assert_eq!(on("Corsair Commander Pro"), Some((true, true))); // the user wants it here
        assert_eq!(on("LG 27GN950-B Monitor"), Some((true, false)));
        assert_eq!(on("Roccat Kone Aimo"), None);
        assert_eq!(on("Razer BlackWidow V3"), Some((true, false)));
        choice.taken.push("Razer mouse".into());
        let on = |name: &str| choice.device("OpenRGB", name.into(), 9, &[]).map(|d| (d.on, d.twin));
        assert_eq!((on("Razer BlackWidow V3"), on("Gaming Mouse")), (Some((false, true)), Some((true, false))));
    }

    #[test]
    fn the_report_names_what_cannot_be_reached() {
        let mut rig = Rig::default();
        rig.add("iCUE", Ok(Box::new(Fake(0, vec![4], true))));
        rig.add("OpenRGB", Err("no server".into()));
        let usb = [("Corsair", "K100"), ("Razer", "Viper")].map(|(vendor, name)| crate::usb::Found { vendor, name: name.into() });
        let out = rig.report(&usb);
        assert_eq!(out["found"], json!([{"vendor": "Razer", "name": "Viper", "hint": "openrgb"}]));
        assert_eq!(out["problems"]["OpenRGB"], "no server");
    }
}
