use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Devices::{DeviceAndDriverInstallation::*, Properties::*},
    Foundation::DEVPROPKEY,
};

pub struct Gpu {
    pub name: String,
    pub driver: String,
}

fn property(set: HDEVINFO, device: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut kind = 0;
    let mut len = 0;
    // SAFETY: the SetupAPI set is live and byte length matches this UTF-16 array.
    let ok = unsafe {
        SetupDiGetDevicePropertyW(
            set,
            device,
            key,
            &mut kind,
            buf.as_mut_ptr().cast(),
            size_of_val(&buf) as u32,
            &mut len,
            0,
        )
    };
    if ok == 0
        || kind != DEVPROP_TYPE_STRING
        || len < 4
        || !len.is_multiple_of(2)
        || len as usize > size_of_val(&buf)
    {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize / 2 - 1]))
}

pub fn detect() -> Vec<Gpu> {
    let mut result = Vec::new();
    // SAFETY: enumerate only present display-class devices. Each data structure
    // declares its actual size. The set is released after the last query.
    unsafe {
        let set = SetupDiGetClassDevsW(&GUID_DEVCLASS_DISPLAY, null(), null_mut(), DIGCF_PRESENT);
        if set == -1 {
            return result;
        }
        let mut device = SP_DEVINFO_DATA {
            cbSize: size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        for i in 0..256 {
            if SetupDiEnumDeviceInfo(set, i, &mut device) == 0 {
                break;
            }
            let name = property(set, &device, &DEVPKEY_Device_FriendlyName)
                .or_else(|| property(set, &device, &DEVPKEY_Device_DeviceDesc))
                .unwrap_or_else(|| "Display adapter".into());
            let driver = property(set, &device, &DEVPKEY_Device_DriverVersion)
                .unwrap_or_else(|| "Unavailable".into());
            result.push(Gpu { name, driver });
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    result
}
