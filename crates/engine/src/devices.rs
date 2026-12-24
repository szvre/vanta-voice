use serde::Serialize;
use std::sync::Arc;
use windows::core::{implement, interface, Interface, Result, HRESULT, PCWSTR};
use windows::Win32::Devices::FunctionDiscovery::{PKEY_DeviceInterface_FriendlyName, PKEY_Device_DeviceDesc, PKEY_Device_FriendlyName};
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    pub adapter: String,
    pub is_default: bool,
    /// Belongs to a known virtual cable
    pub is_virtual: bool,
}

#[derive(Clone, Debug, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceList {
    pub inputs: Vec<Device>,
    pub outputs: Vec<Device>,
    pub cable: Option<Cable>,
}

/// A virtual cable: whatever is played into `render_id` comes out of the
/// microphone that other programs see as `mic_name`.
#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Cable {
    pub render_id: String,
    pub capture_id: String,
    pub mic_name: String,
    pub driver: String,
}

const VIRTUAL: [&str; 7] = [
    "VB-Audio",
    "VoiceMeeter",
    "Virtual Audio Cable",
    "Virtual Audio Driver",
    "Steam Streaming Microphone",
    "SteelSeries Sonar",
    "Virtual Cable",
];

pub fn com() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
}

pub fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn open(id: &str) -> Result<IMMDevice> {
    let w = wide(id);
    unsafe { enumerator()?.GetDevice(PCWSTR(w.as_ptr())) }
}

fn id_of(d: &IMMDevice) -> Result<String> {
    unsafe {
        let p = d.GetId()?;
        let s = p.to_string().unwrap_or_default();
        windows::Win32::System::Com::CoTaskMemFree(Some(p.0 as _));
        Ok(s)
    }
}

fn prop(d: &IMMDevice, k: &PROPERTYKEY) -> String {
    unsafe {
        d.OpenPropertyStore(STGM_READ).and_then(|s| s.GetValue(k)).map(|v| v.to_string()).unwrap_or_default()
    }
}

pub fn default_id(flow: EDataFlow, role: ERole) -> Option<String> {
    unsafe { enumerator().ok()?.GetDefaultAudioEndpoint(flow, role).ok().and_then(|d| id_of(&d).ok()) }
}

fn list_flow(flow: EDataFlow) -> Result<Vec<Device>> {
    let def = default_id(flow, eConsole).unwrap_or_default();
    unsafe {
        let c = enumerator()?.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE)?;
        let mut out = Vec::new();
        for i in 0..c.GetCount()? {
            let Ok(d) = c.Item(i) else { continue };
            let Ok(id) = id_of(&d) else { continue };
            let adapter = prop(&d, &PKEY_DeviceInterface_FriendlyName);
            let mut name = prop(&d, &PKEY_Device_FriendlyName);
            if name.is_empty() {
                name = prop(&d, &PKEY_Device_DeviceDesc);
            }
            let is_virtual = VIRTUAL.iter().any(|v| adapter.contains(v) || name.contains(v));
            out.push(Device { is_default: id == def, id, name, adapter, is_virtual });
        }
        Ok(out)
    }
}

pub fn list() -> Result<DeviceList> {
    let inputs = list_flow(eCapture)?;
    let outputs = list_flow(eRender)?;
    let cable = find_cable(&inputs, &outputs, None);
    Ok(DeviceList { inputs, outputs, cable })
}

/// Pair a playback device with the recording device of the same virtual driver.
pub fn find_cable(inputs: &[Device], outputs: &[Device], wanted: Option<&str>) -> Option<Cable> {
    let make = |o: &Device| {
        let i = inputs.iter().find(|i| i.is_virtual && i.adapter == o.adapter)?;
        Some(Cable { render_id: o.id.clone(), capture_id: i.id.clone(), mic_name: i.name.clone(), driver: o.adapter.clone() })
    };
    if let Some(w) = wanted {
        if let Some(c) = outputs.iter().find(|o| o.id == w && o.is_virtual).and_then(make) {
            return Some(c);
        }
    }
    let rank = |o: &Device| {
        let base = VIRTUAL.iter().position(|v| o.adapter.contains(v) || o.name.contains(v)).unwrap_or(99) * 10;
        // The 16 channel input is for surround, and Sonar only carries its microphone endpoint through.
        base + if o.name.contains("16") { 5 } else { 0 } + if o.adapter.contains("Sonar") && !o.name.contains("Microphone") { 500 } else { 0 }
    };
    let mut v: Vec<&Device> = outputs.iter().filter(|o| o.is_virtual && rank(o) < 500).collect();
    v.sort_by_key(|o| rank(o));
    v.into_iter().find_map(make)
}

/// Called (from a Windows thread) whenever any endpoint or default changes.
#[implement(IMMNotificationClient)]
struct Watcher(Arc<dyn Fn() + Send + Sync>);

#[allow(non_snake_case)]
impl IMMNotificationClient_Impl for Watcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        (self.0)();
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, r: ERole, _: &PCWSTR) -> Result<()> {
        if r == eConsole {
            (self.0)();
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

pub struct Watch(IMMDeviceEnumerator, IMMNotificationClient);
pub fn watch(f: Arc<dyn Fn() + Send + Sync>) -> Result<Watch> {
    let e = enumerator()?;
    let c: IMMNotificationClient = Watcher(f).into();
    unsafe { e.RegisterEndpointNotificationCallback(&c)? };
    Ok(Watch(e, c))
}
impl Drop for Watch {
    fn drop(&mut self) {
        unsafe {
            let _ = self.0.UnregisterEndpointNotificationCallback(&self.1);
        }
    }
}

// Undocumented but unchanged since Windows 7; every audio switcher relies on it.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: windows::core::IUnknown {
    unsafe fn r0(&self) -> HRESULT;
    unsafe fn r1(&self) -> HRESULT;
    unsafe fn r2(&self) -> HRESULT;
    unsafe fn r3(&self) -> HRESULT;
    unsafe fn r4(&self) -> HRESULT;
    unsafe fn r5(&self) -> HRESULT;
    unsafe fn r6(&self) -> HRESULT;
    unsafe fn r7(&self) -> HRESULT;
    unsafe fn r8(&self) -> HRESULT;
    unsafe fn r9(&self) -> HRESULT;
    unsafe fn set_default(&self, id: PCWSTR, role: ERole) -> HRESULT;
}

/// The user's default devices. Driver installers like to replace them, so the
/// app remembers them before and puts them back afterwards.
#[derive(Clone, Debug, Default, Serialize, serde::Deserialize, PartialEq)]
pub struct Defaults(pub Vec<(i32, i32, String)>);

impl Defaults {
    pub fn read() -> Self {
        let mut v = Vec::new();
        for f in [eRender, eCapture] {
            for r in [eConsole, eMultimedia, eCommunications] {
                if let Some(id) = default_id(f, r) {
                    v.push((f.0, r.0, id));
                }
            }
        }
        Self(v)
    }

    /// Puts back only the defaults that now point at a virtual device.
    pub fn restore(&self) -> Result<usize> {
        let l = list()?;
        let clsid = windows::core::GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);
        let pc: IPolicyConfig = unsafe { CoCreateInstance(&clsid, None, CLSCTX_ALL)? };
        let mut n = 0;
        for (f, r, id) in &self.0 {
            let all = if *f == eRender.0 { &l.outputs } else { &l.inputs };
            let now = default_id(EDataFlow(*f), ERole(*r)).unwrap_or_default();
            let hijacked = all.iter().any(|d| d.id == now && d.is_virtual);
            if now != *id && hijacked && all.iter().any(|d| d.id == *id) {
                let w = wide(id);
                unsafe { pc.set_default(PCWSTR(w.as_ptr()), ERole(*r)).ok()? };
                n += 1;
            }
        }
        Ok(n)
    }
}

#[allow(unused)]
fn _assert_interface(p: &IPolicyConfig) -> windows::core::IUnknown {
    p.cast().unwrap()
}
