//! Talks to KWin over D-Bus to find mice and change their speed live.

use std::{fs, os::unix::fs::MetadataExt, process::Command};
use zbus::{
    blocking::{Connection, Proxy, proxy::Builder},
    proxy::CacheProperties,
};

const SERVICE: &str = "org.kde.KWin";
const DEVICES: &str = "/org/kde/KWin/InputDevice";

#[derive(Clone, Debug, PartialEq)]
pub struct Mouse {
    pub sys_name: String,
    pub name: String,
    pub vendor: u32,
    pub product: u32,
}

pub struct Kwin(Connection);

impl Kwin {
    pub fn connect() -> zbus::Result<Self> {
        Connection::session().map(Self)
    }

    fn proxy(&self, path: String, interface: &'static str) -> zbus::Result<Proxy<'static>> {
        Builder::new(&self.0)
            .destination(SERVICE)?
            .path(path)?
            .interface(interface)?
            .cache_properties(CacheProperties::No)
            .build()
    }

    fn device(&self, sys_name: &str) -> zbus::Result<Proxy<'static>> {
        self.proxy(format!("{DEVICES}/{sys_name}"), "org.kde.KWin.InputDevice")
    }

    pub fn mice(&self) -> zbus::Result<Vec<Mouse>> {
        let manager = self.proxy(DEVICES.into(), "org.kde.KWin.InputDeviceManager")?;
        let names: Vec<String> = manager.call("ListPointers", &())?;
        Ok(names
            .into_iter()
            .filter(|n| is_real_mouse(n))
            // A device can vanish between the two calls; skip it.
            .filter_map(|n| self.mouse(n).ok().flatten())
            .collect())
    }

    fn mouse(&self, sys_name: String) -> zbus::Result<Option<Mouse>> {
        let device = self.device(&sys_name)?;
        let usable = !device.get_property::<bool>("touchpad")?
            && device.get_property::<bool>("supportsPointerAccelerationProfileFlat")?;
        Ok(if usable {
            Some(Mouse {
                name: device.get_property("name")?,
                vendor: device.get_property("vendor")?,
                product: device.get_property("product")?,
                sys_name,
            })
        } else {
            None
        })
    }

    /// KDE's own multiplier: 0x to 2x.
    pub fn speed(&self, mouse: &Mouse) -> zbus::Result<f64> {
        let speed: f64 = self.device(&mouse.sys_name)?.get_property("pointerAcceleration")?;
        Ok(1.0 + speed)
    }

    pub fn set_speed(&self, mouse: &Mouse, speed: f64) -> zbus::Result<()> {
        let device = self.device(&mouse.sys_name)?;
        // The flat profile moves the cursor the same distance at any hand speed.
        if !device.get_property::<bool>("pointerAccelerationProfileFlat")? {
            device.set_property("pointerAccelerationProfileFlat", true)?;
        }
        device.set_property("pointerAcceleration", to_setting(speed))?;
        Ok(())
    }
}

fn to_setting(speed: f64) -> f64 {
    ((speed - 1.0).clamp(-1.0, 1.0) * 1000.0).round() / 1000.0
}

/// USB or Bluetooth hardware that reports X and Y movement. This leaves out
/// virtual mice, touchpad twins and media keys on keyboards.
fn is_real_mouse(sys_name: &str) -> bool {
    let base = format!("/sys/class/input/{sys_name}");
    let hex = |file: &str| {
        let text = fs::read_to_string(format!("{base}/device/{file}")).ok()?;
        u64::from_str_radix(text.split_whitespace().last()?, 16).ok()
    };
    let is_virtual = fs::canonicalize(&base).is_ok_and(|p| p.starts_with("/sys/devices/virtual"));
    let bus_ok = match hex("id/bustype") {
        Some(3) => !is_virtual,
        Some(5) => true,
        _ => false,
    };
    bus_ok && hex("capabilities/rel").is_some_and(|rel| rel & 3 == 3)
}

/// Stores the speed KDE applies at the next login, without changing it now.
pub fn save_for_login(mouse: &Mouse, speed: f64) -> std::io::Result<()> {
    Command::new("kwriteconfig6")
        .args(["--file", "kcminputrc", "--group", "Libinput"])
        .args(["--group", &mouse.vendor.to_string()])
        .args(["--group", &mouse.product.to_string()])
        .args(["--group", &mouse.name, "--key", "PointerAcceleration", "--"])
        .arg(to_setting(speed).to_string())
        .status()
        .map(drop)
}

/// Unix time when this user's KWin started, or 0 if it is not running.
pub fn start_time() -> u64 {
    let find = || {
        let uid = fs::metadata("/proc/self").ok()?.uid();
        let stat = fs::read_to_string("/proc/stat").ok()?;
        let boot: u64 = stat.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()?;
        fs::read_dir("/proc").ok()?.flatten().find_map(|dir| {
            let path = dir.path();
            let comm = fs::read_to_string(path.join("comm")).ok()?;
            if comm.trim() != "kwin_wayland" || dir.metadata().ok()?.uid() != uid {
                return None;
            }
            let stat = fs::read_to_string(path.join("stat")).ok()?;
            // Field 22, in 1/100 s; fields are counted after the ")" of the name.
            let ticks: u64 = stat.rsplit_once(')')?.1.split_whitespace().nth(19)?.parse().ok()?;
            Some(boot + ticks / 100)
        })
    };
    find().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_maps_to_kde_range() {
        assert_eq!(to_setting(0.1), -0.9);
        assert_eq!(to_setting(1.0), 0.0);
        assert_eq!(to_setting(5.0), 1.0);
    }

    /// Needs a KDE session and a mouse: `cargo test -- --ignored`.
    #[test]
    #[ignore]
    fn live_speed_change() {
        let kwin = Kwin::connect().unwrap();
        let mice = kwin.mice().unwrap();
        println!("{mice:?}, KWin started at {}", start_time());
        let before = kwin.speed(&mice[0]).unwrap();
        kwin.set_speed(&mice[0], 0.75).unwrap();
        let changed = kwin.speed(&mice[0]).unwrap();
        kwin.set_speed(&mice[0], before).unwrap();
        assert_eq!(changed, 0.75);
        assert_eq!(kwin.speed(&mice[0]).unwrap(), before);
    }
}
