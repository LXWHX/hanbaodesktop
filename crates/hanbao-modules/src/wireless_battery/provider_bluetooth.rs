use super::types::{classify_device_kind, wait_async, RawBatterySample};
use super::usb_receivers::{
    is_xbox_wireless_adapter, lookup_usb_receiver, parse_vid_pid_from_instance,
};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use windows::core::{Interface, GUID, HSTRING, PCWSTR};
use windows::Devices::Bluetooth::GenericAttributeProfile::{
    GattCharacteristicUuids, GattCommunicationStatus, GattDeviceService, GattServiceUuids,
};
use windows::Devices::Bluetooth::{
    BluetoothCacheMode, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Foundation::IPropertyValue;
use windows::Storage::Streams::DataReader;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
    SetupDiGetDeviceInstanceIdW, SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT,
    HDEVINFO, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{
    DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING,
};
use windows::Win32::Foundation::HWND;

struct DeviceInfoSet(HDEVINFO);
impl Drop for DeviceInfoSet {
    fn drop(&mut self) {
        unsafe {
            let _ = SetupDiDestroyDeviceInfoList(self.0);
        }
    }
}

fn pnp_address(instance: &str) -> Option<String> {
    let upper = instance.to_ascii_uppercase();
    for marker in ["DEV_", "_"] {
        if let Some(pos) = upper.find(marker) {
            let rest = &upper[pos + marker.len()..];
            let hex: String = rest
                .chars()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            if hex.len() == 12 {
                return Some(hex);
            }
        }
    }
    None
}

fn read_devprop(
    set: HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<(DEVPROPTYPE, Vec<u8>)> {
    let mut prop_type = DEVPROPTYPE::default();
    let mut buf = [0u8; 512];
    let mut size = 0u32;
    unsafe {
        SetupDiGetDevicePropertyW(
            set,
            data,
            key,
            &mut prop_type,
            Some(&mut buf),
            Some(&mut size),
            0,
        )
        .ok()?;
    }
    Some((prop_type, buf.get(..size as usize)?.to_vec()))
}

fn read_devprop_string(set: HDEVINFO, data: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
    let (ty, bytes) = read_devprop(set, data, key)?;
    if ty != DEVPROP_TYPE_STRING || bytes.len() < 2 {
        return None;
    }
    let u16s: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
    let s = String::from_utf16_lossy(&u16s[..end]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

fn format_guid_le(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 16 || bytes.iter().all(|&b| b == 0) {
        return None;
    }
    let d1 = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let d2 = u16::from_le_bytes([bytes[4], bytes[5]]);
    let d3 = u16::from_le_bytes([bytes[6], bytes[7]]);
    Some(format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        d1, d2, d3, bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15]
    ))
}

#[derive(Clone)]
struct PnpBattery {
    instance: String,
    address: String,
    container: Option<String>,
    friendly_name: Option<String>,
    percent: u8,
}

fn collect_pnp_batteries() -> Vec<PnpBattery> {
    const DEVPKEY_BATTERY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
        pid: 2,
    };
    const DEVPKEY_CONTAINER: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c),
        pid: 2,
    };
    const DEVPKEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 14,
    };
    const DEVPKEY_DEVICE_DESC: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
        pid: 2,
    };

    let Ok(raw_set) = (unsafe {
        SetupDiGetClassDevsW(
            None,
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_ALLCLASSES,
        )
    }) else {
        return Vec::new();
    };
    let set = DeviceInfoSet(raw_set);

    let mut out = Vec::new();
    for i in 0..4096u32 {
        let mut data = SP_DEVINFO_DATA {
            cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
            ..Default::default()
        };
        if unsafe { SetupDiEnumDeviceInfo(set.0, i, &mut data) }.is_err() {
            break;
        }
        let mut id_buf = [0u16; 512];
        let mut id_len = 0u32;
        if unsafe { SetupDiGetDeviceInstanceIdW(set.0, &data, Some(&mut id_buf), Some(&mut id_len)) }
            .is_err()
        {
            continue;
        }
        let instance = String::from_utf16_lossy(
            &id_buf[..(id_len as usize).saturating_sub(1).min(id_buf.len())],
        );
        let upper = instance.to_ascii_uppercase();
        if !upper.starts_with("BTHENUM\\")
            && !upper.starts_with("BTHLE\\")
            && !upper.starts_with("BTHLEDEVICE\\")
            && !upper.starts_with("HID\\")
        {
            continue;
        }
        let Some(pct) = read_devprop(set.0, &data, &DEVPKEY_BATTERY).and_then(|(ty, bytes)| {
            (ty == DEVPROP_TYPE_BYTE && bytes.len() == 1 && bytes[0] <= 100).then_some(bytes[0])
        }) else {
            continue;
        };
        let address = pnp_address(&instance).unwrap_or_default();
        let container = read_devprop(set.0, &data, &DEVPKEY_CONTAINER).and_then(|(ty, bytes)| {
            if ty == DEVPROP_TYPE_GUID {
                format_guid_le(&bytes)
            } else {
                None
            }
        });
        let friendly_name = read_devprop_string(set.0, &data, &DEVPKEY_FRIENDLY_NAME)
            .or_else(|| read_devprop_string(set.0, &data, &DEVPKEY_DEVICE_DESC));

        if !address.is_empty() || container.is_some() || friendly_name.is_some() {
            out.push(PnpBattery {
                instance,
                address,
                container,
                friendly_name,
                percent: pct,
            });
        }
    }
    out
}

fn read_ble_gatt_battery(id: &HSTRING, abort: &AtomicBool) -> Option<u8> {
    let le = wait_async(BluetoothLEDevice::FromIdAsync(id), abort)?;
    let services_res = wait_async(
        le.GetGattServicesForUuidWithCacheModeAsync(
            GattServiceUuids::Battery().ok()?,
            BluetoothCacheMode::Uncached,
        ),
        abort,
    )?;
    if services_res.Status().ok()? != GattCommunicationStatus::Success {
        let _ = le.Close();
        return None;
    }
    let services = services_res.Services().ok()?;
    if services.Size().ok()? == 0 {
        let _ = le.Close();
        return None;
    }
    let service: GattDeviceService = services.GetAt(0).ok()?;
    let chars_res = wait_async(
        service.GetCharacteristicsForUuidWithCacheModeAsync(
            GattCharacteristicUuids::BatteryLevel().ok()?,
            BluetoothCacheMode::Uncached,
        ),
        abort,
    )?;
    let mut found = None;
    if chars_res.Status().ok()? == GattCommunicationStatus::Success {
        let chars = chars_res.Characteristics().ok()?;
        if chars.Size().ok()? > 0 {
            let ch = chars.GetAt(0).ok()?;
            if let Some(val_res) =
                wait_async(ch.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached), abort)
            {
                if val_res.Status().ok()? == GattCommunicationStatus::Success {
                    if let Ok(buf) = val_res.Value() {
                        if let Ok(reader) = DataReader::FromBuffer(&buf) {
                            if let Ok(byte) = reader.ReadByte() {
                                if byte <= 100 {
                                    found = Some(byte);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = service.Close();
    let _ = le.Close();
    found
}

fn is_generic_pnp_name(name: &str) -> bool {
    let lower = name.trim().to_ascii_lowercase();
    lower.is_empty()
        || lower == "hid-compliant mouse"
        || lower == "hid-compliant keyboard"
        || lower == "hid-compliant device"
        || lower == "conformant hid device"
        || lower.starts_with("符合 hid")
        || lower.starts_with("bluetooth low energy gatt")
}

pub fn is_ignored_phone_link_endpoint(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    if lower.contains("phone link")
        || lower.contains("your phone")
        || lower.contains("手机互联")
        || lower.contains("phone connection")
    {
        return true;
    }
    let is_oneplus = lower.contains("oneplus") || lower.contains("一加");
    if is_oneplus {
        let is_accessory = lower.contains("buds")
            || lower.contains("ear")
            || lower.contains("headset")
            || lower.contains("band")
            || lower.contains("watch")
            || lower.contains("耳机")
            || lower.contains("手环")
            || lower.contains("手表");
        return !is_accessory;
    }
    false
}

pub fn probe_bluetooth_and_pnp(abort: &AtomicBool) -> Vec<RawBatterySample> {
    let pnp = collect_pnp_batteries();
    let mut pnp_by_addr: HashMap<String, usize> = HashMap::new();
    let mut pnp_by_container: HashMap<String, usize> = HashMap::new();
    for (idx, item) in pnp.iter().enumerate() {
        if !item.address.is_empty() {
            pnp_by_addr.entry(item.address.clone()).or_insert(idx);
        }
        if let Some(c) = &item.container {
            pnp_by_container.entry(c.clone()).or_insert(idx);
        }
    }

    let mut matched_pnp = HashSet::new();
    let mut samples: Vec<RawBatterySample> = Vec::new();
    let mut seen_ids: HashSet<String> = HashSet::new();

    let selectors = [
        (
            false,
            BluetoothDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
        ),
        (
            true,
            BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(
                BluetoothConnectionStatus::Connected,
            ),
        ),
    ];

    for (is_ble, selector_res) in selectors {
        if abort.load(Ordering::Relaxed) {
            break;
        }
        let Ok(selector) = selector_res else { continue };
        let filter = HSTRING::from(format!(
            "({}) AND System.Devices.Aep.IsConnected:=System.StructuredQueryType.Boolean#True AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True",
            selector
        ));
        let Some(infos) = wait_async(DeviceInformation::FindAllAsyncAqsFilter(&filter), abort)
        else {
            continue;
        };
        let count = infos.Size().unwrap_or(0);
        for idx in 0..count {
            if abort.load(Ordering::Relaxed) {
                break;
            }
            let Ok(info) = infos.GetAt(idx) else { continue };
            let Ok(id_hs) = info.Id() else { continue };
            let name = info.Name().ok().map(|s| s.to_string()).unwrap_or_default();
            if name.trim().is_empty() || is_ignored_phone_link_endpoint(&name) {
                continue;
            }

            let container_str = info
                .Properties()
                .ok()
                .and_then(|props| {
                    let key = HSTRING::from("System.Devices.ContainerId");
                    props.Lookup(&key).ok()
                })
                .and_then(|val| {
                    let pv = val.cast::<IPropertyValue>().ok()?;
                    let g = pv.GetGuid().ok()?;
                    if g == GUID::zeroed() {
                        return None;
                    }
                    Some(format!(
                        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
                        g.data1,
                        g.data2,
                        g.data3,
                        g.data4[0],
                        g.data4[1],
                        g.data4[2],
                        g.data4[3],
                        g.data4[4],
                        g.data4[5],
                        g.data4[6],
                        g.data4[7]
                    ))
                });

            let addr_hex = if is_ble {
                wait_async(BluetoothLEDevice::FromIdAsync(&id_hs), abort).and_then(|d| {
                    let addr = d.BluetoothAddress().ok().map(|a| format!("{:012X}", a));
                    let _ = d.Close();
                    addr
                })
            } else {
                wait_async(BluetoothDevice::FromIdAsync(&id_hs), abort).and_then(|d| {
                    let addr = d.BluetoothAddress().ok().map(|a| format!("{:012X}", a));
                    let _ = d.Close();
                    addr
                })
            };

            let mut pct_and_src: Option<(u8, &'static str)> = None;
            if let Some(addr) = addr_hex.as_ref() {
                if let Some(&p_idx) = pnp_by_addr.get(addr) {
                    matched_pnp.insert(p_idx);
                    pct_and_src = Some((pnp[p_idx].percent, "Bluetooth PnP"));
                }
            }
            if pct_and_src.is_none() {
                if let Some(c) = container_str.as_ref() {
                    if let Some(&p_idx) = pnp_by_container.get(c) {
                        matched_pnp.insert(p_idx);
                        pct_and_src = Some((pnp[p_idx].percent, "Bluetooth PnP"));
                    }
                }
            }
            if pct_and_src.is_none() && is_ble {
                if let Some(pct) = read_ble_gatt_battery(&id_hs, abort) {
                    pct_and_src = Some((pct, "BLE GATT"));
                }
            }

            let Some((percent, source)) = pct_and_src else {
                continue;
            };

            let dev_key = addr_hex
                .map(|a| format!("bt:{}", a))
                .unwrap_or_else(|| format!("bt:{}", id_hs));
            if !seen_ids.insert(dev_key.clone()) {
                continue;
            }
            samples.push(RawBatterySample {
                id: dev_key,
                name: name.clone(),
                kind: classify_device_kind(&name).to_string(),
                percent,
                charging: false,
                connected: true,
                source: source.to_string(),
                native_est_mins: None,
                priority: if source == "BLE GATT" { 75 } else { 70 },
            });
        }
    }

    // Fallback: emit unmatched PnP battery nodes (e.g. HID over GATT mice/keyboards or 2.4G receivers)
    for (idx, item) in pnp.into_iter().enumerate() {
        if matched_pnp.contains(&idx) {
            continue;
        }
        let vid_pid = parse_vid_pid_from_instance(&item.instance);
        if vid_pid.is_some_and(|(vid, pid)| is_xbox_wireless_adapter(vid, pid)) {
            continue;
        }
        let resolved = vid_pid.and_then(|(vid, pid)| {
            lookup_usb_receiver(vid, pid, item.friendly_name.as_deref())
        });
        let (name, kind) = if let Some((rx_name, rx_kind)) = resolved {
            (rx_name, rx_kind.to_string())
        } else {
            let Some(name) = item.friendly_name.filter(|n| !is_generic_pnp_name(n)) else {
                continue;
            };
            let k = classify_device_kind(&name).to_string();
            (name, k)
        };
        let dev_key = if !item.address.is_empty() {
            format!("bt:{}", item.address)
        } else if let Some(c) = item.container {
            format!("pnp:{}", c)
        } else {
            format!("pnp:{}", item.instance)
        };
        if !seen_ids.insert(dev_key.clone()) {
            continue;
        }
        samples.push(RawBatterySample {
            id: dev_key,
            kind,
            name,
            percent: item.percent,
            charging: false,
            connected: true,
            source: "Windows PnP".to_string(),
            native_est_mins: None,
            priority: 50,
        });
    }

    samples
}

#[cfg(test)]
mod tests {
    use super::is_ignored_phone_link_endpoint;

    #[test]
    fn filters_phone_link_and_oneplus_phone_but_keeps_accessories() {
        assert!(is_ignored_phone_link_endpoint("Phone Link"));
        assert!(is_ignored_phone_link_endpoint("一加 13"));
        assert!(is_ignored_phone_link_endpoint("OnePlus 12"));
        assert!(!is_ignored_phone_link_endpoint("OnePlus Buds Pro 3"));
        assert!(!is_ignored_phone_link_endpoint("一加 Watch 2"));
        assert!(!is_ignored_phone_link_endpoint("AirPods Pro"));
    }
}
