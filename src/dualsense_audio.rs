use serde::Serialize;
use std::f32::consts::PI;
use std::mem::size_of;
use std::time::Duration;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    AUDCLNT_SHAREMODE_SHARED, DEVICE_STATE_ACTIVE, IAudioClient, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, MMDeviceEnumerator, eRender,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, STGM_READ,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::core::GUID;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces,
    SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid,
    HidD_GetPreparsedData, HidP_GetCaps,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_IO_PENDING, GENERIC_READ, GENERIC_WRITE, GetLastError, HANDLE,
    INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    WriteFile,
};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const SONY_VID: u16 = 0x054C;
const DUALSENSE_PID: u16 = 0x0CE6;
const DUALSENSE_EDGE_PID: u16 = 0x0DF2;

/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const FLOAT_TAG: u16 = 3;
const EXTENSIBLE_TAG: u16 = 0xfffe;
const FLOAT_SUBTYPE: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

#[derive(Debug, Clone, Serialize)]
pub struct DualSenseAudioStatus {
    pub hid_connected: bool,
    pub usb_wired: bool,
    pub pad_model: String,
    pub headphones_plugged: bool,
    pub endpoint_name: String,
    pub endpoint_channels: u16,
    pub endpoint_rate: u32,
    pub ready: bool,
    pub summary: String,
    pub hint: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SpeakerPath {
    Speaker,
    Jack,
}

struct HidPadInfo {
    path: Vec<u16>,
    model: &'static str,
    bluetooth: bool,
    output_len: usize,
    headphones_plugged: bool,
}

fn is_dualsense_pid(pid: u16) -> Option<&'static str> {
    match pid {
        DUALSENSE_PID => Some("PS5 DualSense"),
        DUALSENSE_EDGE_PID => Some("PS5 DualSense Edge"),
        _ => None,
    }
}

pub fn is_dualsense_endpoint_name(name: &str) -> bool {
    name.contains("DualSense") || name.contains("Wireless Controller")
}

/// Builds the 48-byte DualSense USB HID output report `0x02` that switches channels 1 & 2
/// between the built-in controller speaker (with preamp) and the 3.5 mm headphone jack.
fn build_usb_audio_path_report(output_len: usize, path: SpeakerPath) -> Vec<u8> {
    const COMMON: usize = 1;
    const VOLUME: usize = COMMON + 5;
    const CONTROL: usize = COMMON + 7;
    const CONTROL2: usize = COMMON + 37;
    const AUDIO_CONTROL_ENABLE: u8 = 0x80;
    const SPEAKER_VOLUME_ENABLE: u8 = 0x20;
    const AUDIO_CONTROL2_ENABLE: u8 = 0x80;
    const SPEAKER_VOLUME: u8 = 0x64;
    const SPEAKER_OUTPUT_PATH: u8 = 3 << 4;
    const SPEAKER_PREAMP: u8 = 0x02;

    let len = output_len.max(48);
    let mut report = vec![0u8; len];
    report[0] = 0x02;
    report[COMMON] |= AUDIO_CONTROL_ENABLE;
    match path {
        SpeakerPath::Speaker => {
            report[COMMON] |= SPEAKER_VOLUME_ENABLE;
            report[VOLUME] = SPEAKER_VOLUME;
            report[CONTROL] = SPEAKER_OUTPUT_PATH;
            report[COMMON + 1] |= AUDIO_CONTROL2_ENABLE;
            report[CONTROL2] = SPEAKER_PREAMP;
        }
        SpeakerPath::Jack => {
            report[CONTROL] = 0;
        }
    }
    report
}

fn hid_device_paths() -> Vec<Vec<u16>> {
    let mut paths = Vec::new();
    unsafe {
        let mut guid = std::mem::zeroed();
        HidD_GetHidGuid(&mut guid);
        let set = SetupDiGetClassDevsW(
            &guid,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if set == INVALID_HANDLE_VALUE as isize {
            return paths;
        }
        for index in 0.. {
            let mut iface = SP_DEVICE_INTERFACE_DATA {
                cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..std::mem::zeroed()
            };
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &guid, index, &mut iface) == 0 {
                break;
            }
            let mut size = 0u32;
            SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                std::ptr::null_mut(),
                0,
                &mut size,
                std::ptr::null_mut(),
            );
            if size == 0 {
                continue;
            }
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let detail = buf.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                set,
                &iface,
                detail,
                size,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ) == 0
            {
                continue;
            }
            let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
            let room = (size as usize
                - std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath))
                / 2;
            let wide = std::slice::from_raw_parts(start, room);
            let end = wide.iter().position(|&c| c == 0).unwrap_or(room);
            paths.push(wide[..end].to_vec());
        }
        SetupDiDestroyDeviceInfoList(set);
    }
    paths
}

fn open_hid_handle(path: &[u16]) -> Option<HANDLE> {
    let mut wide = path.to_vec();
    wide.push(0);
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_OVERLAPPED,
            std::ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        None
    } else {
        Some(handle)
    }
}

fn read_hid_report_lengths(handle: HANDLE) -> Option<(usize, usize)> {
    unsafe {
        let mut preparsed = 0isize;
        if !HidD_GetPreparsedData(handle, &mut preparsed) || preparsed == 0 {
            return None;
        }
        let mut caps: HIDP_CAPS = std::mem::zeroed();
        let status = HidP_GetCaps(preparsed, &mut caps);
        HidD_FreePreparsedData(preparsed);
        if status >= 0 && caps.InputReportByteLength > 0 {
            Some((
                caps.InputReportByteLength as usize,
                caps.OutputReportByteLength as usize,
            ))
        } else {
            None
        }
    }
}

fn probe_headphones_plugged(handle: HANDLE, input_len: usize, bluetooth: bool) -> bool {
    if bluetooth || input_len < 55 {
        return false;
    }
    unsafe {
        let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        if event.is_null() {
            return false;
        }
        let mut buf = vec![0u8; input_len];
        let mut ov: OVERLAPPED = std::mem::zeroed();
        ov.hEvent = event;
        let mut got = 0u32;
        let ok = ReadFile(
            handle,
            buf.as_mut_ptr(),
            buf.len() as u32,
            std::ptr::null_mut(),
            &mut ov,
        );
        let read_ok = if ok != 0 {
            GetOverlappedResult(handle, &ov, &mut got, 1) != 0
        } else if GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(event, 80) == WAIT_OBJECT_0 {
                GetOverlappedResult(handle, &ov, &mut got, 0) != 0
            } else {
                CancelIoEx(handle, &ov);
                let _ = GetOverlappedResult(handle, &ov, &mut got, 1);
                false
            }
        } else {
            false
        };
        CloseHandle(event);
        read_ok && (got as usize) > 54 && buf[0] == 0x01 && (buf[54] & 0x01) != 0
    }
}

fn write_hid_report(handle: HANDLE, report: &[u8]) -> Result<(), String> {
    unsafe {
        let event = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        if event.is_null() {
            return Err("无法创建 HID 写入事件".into());
        }
        let mut ov: OVERLAPPED = std::mem::zeroed();
        ov.hEvent = event;
        let mut written = 0u32;
        let ok = WriteFile(
            handle,
            report.as_ptr(),
            report.len() as u32,
            std::ptr::null_mut(),
            &mut ov,
        );
        let res = if ok != 0 {
            GetOverlappedResult(handle, &ov, &mut written, 1) != 0
        } else if GetLastError() == ERROR_IO_PENDING {
            if WaitForSingleObject(event, 300) == WAIT_OBJECT_0 {
                GetOverlappedResult(handle, &ov, &mut written, 0) != 0
            } else {
                CancelIoEx(handle, &ov);
                let _ = GetOverlappedResult(handle, &ov, &mut written, 1);
                false
            }
        } else {
            false
        };
        CloseHandle(event);
        if res && (written as usize) > 0 {
            Ok(())
        } else {
            Err("向 PS5 手柄写入扬声器路由指令失败（可能被其他程序独占）".into())
        }
    }
}

fn find_dualsense_hid() -> Option<HidPadInfo> {
    let mut bt_fallback: Option<HidPadInfo> = None;
    for path in hid_device_paths() {
        let lower = String::from_utf16_lossy(&path).to_ascii_lowercase();
        if !lower.contains("054c") {
            continue;
        }
        let Some(handle) = open_hid_handle(&path) else {
            continue;
        };
        let mut attrs = HIDD_ATTRIBUTES {
            Size: size_of::<HIDD_ATTRIBUTES>() as u32,
            VendorID: 0,
            ProductID: 0,
            VersionNumber: 0,
        };
        let model = unsafe {
            if HidD_GetAttributes(handle, &mut attrs) && attrs.VendorID == SONY_VID {
                is_dualsense_pid(attrs.ProductID)
            } else {
                None
            }
        };
        let Some(model) = model else {
            unsafe { CloseHandle(handle) };
            continue;
        };
        let Some((input_len, output_len)) = read_hid_report_lengths(handle) else {
            unsafe { CloseHandle(handle) };
            continue;
        };
        let bluetooth = lower.contains("{00001124-") || input_len > 64;
        let headphones_plugged = probe_headphones_plugged(handle, input_len, bluetooth);
        unsafe { CloseHandle(handle) };

        let info = HidPadInfo {
            path,
            model,
            bluetooth,
            output_len,
            headphones_plugged,
        };
        if !bluetooth {
            return Some(info);
        }
        if bt_fallback.is_none() {
            bt_fallback = Some(info);
        }
    }
    bt_fallback
}

struct EndpointInfo {
    device: IMMDevice,
    name: String,
    channels: u16,
    sample_rate: u32,
}

unsafe fn find_dualsense_wasapi_endpoint() -> windows::core::Result<Option<EndpointInfo>> {
    unsafe {
        let devices: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let list = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let count = list.GetCount()?;
        let mut fallback_non4: Option<EndpointInfo> = None;

        for i in 0..count {
            let Ok(device) = list.Item(i) else { continue };
            let Ok(store) = device.OpenPropertyStore(STGM_READ) else {
                continue;
            };
            let Ok(mut value) = store.GetValue(&FRIENDLY_NAME) else {
                continue;
            };
            let inner = &value.Anonymous.Anonymous;
            let name = if inner.vt == VT_LPWSTR && !inner.Anonymous.pwszVal.is_null() {
                inner.Anonymous.pwszVal.to_string().unwrap_or_default()
            } else {
                String::new()
            };
            let _ = PropVariantClear(&mut value);
            if !is_dualsense_endpoint_name(&name) {
                continue;
            }
            let Ok(client) = device.Activate::<IAudioClient>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(format) = client.GetMixFormat() else {
                continue;
            };
            if format.is_null() {
                continue;
            }
            let channels = (*format).nChannels;
            let sample_rate = (*format).nSamplesPerSec;
            CoTaskMemFree(Some(format as *const _));

            let ep = EndpointInfo {
                device,
                name,
                channels,
                sample_rate,
            };
            if channels == 4 {
                return Ok(Some(ep));
            }
            if fallback_non4.is_none() {
                fallback_non4 = Some(ep);
            }
        }
        Ok(fallback_non4)
    }
}

pub fn inspect_dualsense_audio() -> DualSenseAudioStatus {
    let hid = find_dualsense_hid();
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let endpoint = unsafe { find_dualsense_wasapi_endpoint() }.ok().flatten();

    let (hid_connected, usb_wired, pad_model, headphones_plugged) = match &hid {
        Some(h) => (true, !h.bluetooth, h.model.to_string(), h.headphones_plugged),
        None => (false, false, String::new(), false),
    };
    let (endpoint_name, endpoint_channels, endpoint_rate) = match &endpoint {
        Some(ep) => (ep.name.clone(), ep.channels, ep.sample_rate),
        None => (String::new(), 0, 0),
    };

    let ready = usb_wired && endpoint_channels == 4;
    let (summary, hint) = if ready && headphones_plugged {
        (
            format!("{pad_model} USB 4声道已就绪（检测到 3.5mm 耳机已插入）"),
            "当前手柄 3.5mm 接口已插耳机，音频将自动输出到耳机口；拔下耳机后将自动切回手柄内置扬声器。".into(),
        )
    } else if ready {
        (
            format!("{pad_model} USB 4声道内置扬声器已就绪 ({}Hz)", endpoint_rate),
            format!("音频设备：{endpoint_name}（第 1/2 通道输出内置扬声器警用频道，第 3/4 通道输出精细震动）"),
        )
    } else if hid_connected && !usb_wired {
        (
            format!("检测到蓝牙 {pad_model}（蓝牙模式不支持内置扬声器）"),
            "请改用 USB-C 数据线直连电脑，Windows 将自动识别 4 声道 DualSense 音频设备。".into(),
        )
    } else if usb_wired && endpoint_channels == 0 {
        (
            format!("已连 USB {pad_model}，但未启用手柄音频设备"),
            "请在 Windows「声音设置 → 播放设备」中启用 DualSense Wireless Controller 扬声器（4 声道）。".into(),
        )
    } else if usb_wired && endpoint_channels != 4 {
        (
            format!("已连 USB {pad_model}，但音频设备为 {endpoint_channels} 声道（需 4 声道）"),
            format!("当前设备：{endpoint_name}。请在 Windows 声音属性中恢复 DualSense 默认 4 声道 48000 Hz 格式。"),
        )
    } else {
        (
            "未检测到 USB 有线 PS5 DualSense 手柄".into(),
            "用 USB 数据线连接 PS5 DualSense 手柄后点击刷新即可一键测试手柄发声。".into(),
        )
    };

    DualSenseAudioStatus {
        hid_connected,
        usb_wired,
        pad_model,
        headphones_plugged,
        endpoint_name,
        endpoint_channels,
        endpoint_rate,
        ready,
        summary,
        hint,
    }
}

/// Synthesizes a realistic ~1.15s Vice City police-dispatch radio squelch + tone cue (mono f32).
fn synth_police_radio_cue(sample_rate: u32, gain_db: i32) -> Vec<f32> {
    let clamped_db = gain_db.clamp(-12, 15) as f32;
    let linear_gain = 10f32.powf(clamped_db / 20.0);
    // Base -10 dBFS so +6 dB is crisp & loud on DualSense's small speaker without harsh clipping.
    let base_amp = 0.32 * linear_gain;

    let sr = sample_rate.max(16_000) as f32;
    let total_samples = (sr * 1.15) as usize;
    let mut out = vec![0.0f32; total_samples];

    // Simple deterministic LCG for VHF radio static burst.
    let mut rng: u32 = 0x5EED_C0DE;
    let mut next_noise = || -> f32 {
        rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
        let u = ((rng >> 9) as f32) / ((1u32 << 23) as f32);
        u * 2.0 - 1.0
    };
    let mut lp_state = 0.0f32;
    let mut hp_prev_in = 0.0f32;
    let mut hp_prev_out = 0.0f32;

    let add_tone = |buf: &mut [f32], t0: f32, dur: f32, f_start: f32, f_end: f32, amp: f32| {
        let i0 = (t0 * sr) as usize;
        let n = (dur * sr) as usize;
        let fade = ((0.008 * sr) as usize).max(1);
        let mut phase = 0.0f32;
        for k in 0..n {
            let idx = i0 + k;
            if idx >= buf.len() {
                break;
            }
            let frac = k as f32 / n.max(1) as f32;
            let freq = f_start + (f_end - f_start) * frac;
            phase += 2.0 * PI * freq / sr;
            let env = if k < fade {
                k as f32 / fade as f32
            } else if k + fade > n {
                (n - k) as f32 / fade as f32
            } else {
                1.0
            };
            // Fundamental + slight 2nd/3rd harmonic gives crisp handheld-radio presence on a tiny speaker.
            let wave = phase.sin() + 0.22 * (2.0 * phase).sin() + 0.10 * (3.0 * phase).sin();
            buf[idx] += wave * amp * env;
        }
    };

    let mut add_squelch = |buf: &mut [f32], t0: f32, dur: f32, amp: f32| {
        let i0 = (t0 * sr) as usize;
        let n = (dur * sr) as usize;
        let fade = ((0.006 * sr) as usize).max(1);
        for k in 0..n {
            let idx = i0 + k;
            if idx >= buf.len() {
                break;
            }
            let raw = next_noise();
            // Band-pass (~800 Hz - 3200 Hz) to sound like an authentic police handheld radio squelch.
            lp_state += 0.30 * (raw - lp_state);
            let hp = 0.86 * (hp_prev_out + lp_state - hp_prev_in);
            hp_prev_in = lp_state;
            hp_prev_out = hp;
            let env = if k < fade {
                k as f32 / fade as f32
            } else if k + fade > n {
                (n - k) as f32 / fade as f32
            } else {
                1.0
            };
            buf[idx] += hp * amp * env;
        }
    };

    // 1) Opening radio squelch "沙-"
    add_squelch(&mut out, 0.02, 0.065, 0.55);
    // 2) Classic dual-tone police dispatch call "嘟-嘟!" (988 Hz -> 1318.5 Hz)
    add_tone(&mut out, 0.10, 0.13, 988.0, 988.0, 0.90);
    add_tone(&mut out, 0.25, 0.14, 1318.5, 1318.5, 0.95);
    // 3) Attention radio chirp (1568 Hz -> 1175 Hz)
    add_tone(&mut out, 0.45, 0.16, 1568.0, 1175.0, 0.85);
    // 4) Short confirmation pip + tail squelch click "咔"
    add_tone(&mut out, 0.66, 0.10, 1046.5, 1046.5, 0.85);
    add_squelch(&mut out, 0.80, 0.085, 0.50);

    for s in &mut out {
        // Smooth soft-clip via tanh so high gain stays loud and distortion-free.
        *s = (*s * base_amp).tanh().clamp(-0.96, 0.96);
    }
    out
}

/// Switches the wired DualSense audio path to its built-in speaker, plays the police-radio test cue
/// exclusively on channels 1 & 2 via 4-channel WASAPI shared mode, and restores audio path cleanly.
pub fn test_dualsense_speaker(gain_db: i32) -> Result<String, String> {
    let clamped_db = gain_db.clamp(-12, 15);
    let hid = find_dualsense_hid().ok_or_else(|| {
        "未检测到 PS5 DualSense 手柄，请先使用 USB-C 数据线直连电脑后再测试。".to_string()
    })?;
    if hid.bluetooth {
        return Err("当前 PS5 手柄为蓝牙连接，手柄内置扬声器与警用频道播报需使用 USB 数据线直连。".into());
    }

    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let ep = unsafe { find_dualsense_wasapi_endpoint() }
        .map_err(|e| format!("枚举 Windows 音频设备失败: {e}"))?
        .ok_or_else(|| {
            "未找到 DualSense 音频输出设备，请在 Windows 声音设置中确认未被禁用。".to_string()
        })?;
    if ep.channels != 4 {
        return Err(format!(
            "检测到设备「{}」当前为 {} 声道，需 4 声道 USB DualSense 音频设备才能驱动手柄内置扬声器。",
            ep.name, ep.channels
        ));
    }

    // Open HID handle & switch DualSense output path to internal speaker (unless 3.5mm headphones are plugged).
    let handle = open_hid_handle(&hid.path)
        .ok_or_else(|| "无法打开 PS5 手柄 HID 控制通道（请确认没有其他软件独占手柄）。".to_string())?;
    let switched_to_speaker = !hid.headphones_plugged;
    if switched_to_speaker {
        let speaker_report = build_usb_audio_path_report(hid.output_len, SpeakerPath::Speaker);
        if let Err(e) = write_hid_report(handle, &speaker_report) {
            unsafe { CloseHandle(handle) };
            return Err(e);
        }
        // Let the DualSense internal DAC/preamp settle briefly before streaming audio.
        std::thread::sleep(Duration::from_millis(35));
    }

    let play_res = unsafe { play_cue_on_channels_1_2(&ep.device, clamped_db) };

    if switched_to_speaker {
        std::thread::sleep(Duration::from_millis(40));
        let jack_report = build_usb_audio_path_report(hid.output_len, SpeakerPath::Jack);
        let _ = write_hid_report(handle, &jack_report);
    }
    unsafe { CloseHandle(handle) };

    play_res?;

    if hid.headphones_plugged {
        Ok(format!(
            "已向 {}（{}，增益 {:+} dB）播放警用频道测试音！检测到 3.5mm 耳机已插入，声音已从耳机口输出。",
            hid.model, ep.name, clamped_db
        ))
    } else {
        Ok(format!(
            "已通过 {} 内置扬声器播放警用频道呼叫音（{} · {} Hz · 增益 {:+} dB）！如听清提示音即代表游戏内警用频道播报完全就绪。",
            hid.model, ep.name, ep.sample_rate, clamped_db
        ))
    }
}

unsafe fn play_cue_on_channels_1_2(device: &IMMDevice, gain_db: i32) -> Result<(), String> {
    unsafe {
        let client: IAudioClient = device
            .Activate(CLSCTX_ALL, None)
            .map_err(|e| format!("激活 DualSense 音频客户端失败: {e}"))?;
        let format = client
            .GetMixFormat()
            .map_err(|e| format!("读取 DualSense 混音格式失败: {e}"))?;
        if format.is_null() {
            return Err("DualSense 返回了空的音频格式".into());
        }
        let f = *format;
        let is_float = f.wFormatTag == FLOAT_TAG
            || (f.wFormatTag == EXTENSIBLE_TAG && f.cbSize >= 22 && {
                let sub = (format as *const u8)
                    .add(24)
                    .cast::<GUID>()
                    .read_unaligned();
                sub == FLOAT_SUBTYPE
            });
        let channels = usize::from(f.nChannels);
        let rate = f.nSamplesPerSec;
        let bits = f.wBitsPerSample;

        // 100 ms buffer in 100-ns units
        let init_res = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 1_000_000, 0, format, None);
        CoTaskMemFree(Some(format as *const _));
        init_res.map_err(|e| format!("初始化 DualSense WASAPI 共享模式失败: {e}"))?;

        if channels < 4 {
            return Err(format!("DualSense 音频通道数不足 ({channels})"));
        }
        if !(is_float && bits == 32 || !is_float && bits == 16) {
            return Err(format!("不支持的 DualSense 音频采样格式: float={is_float}, bits={bits}"));
        }

        let buf_frames = client
            .GetBufferSize()
            .map_err(|e| format!("读取 WASAPI 缓冲区大小失败: {e}"))?;
        let render: IAudioRenderClient = client
            .GetService()
            .map_err(|e| format!("获取 WASAPI 渲染服务失败: {e}"))?;

        let cue = synth_police_radio_cue(rate, gain_db);
        // Append 120ms trailing silence so the hardware buffer drains completely before Stop().
        let tail_silence = (rate as usize * 120) / 1000;
        let total_frames = cue.len() + tail_silence;
        let mut cursor = 0usize;

        client
            .Start()
            .map_err(|e| format!("启动 DualSense 音频流失败: {e}"))?;

        while cursor < total_frames {
            let padding = client
                .GetCurrentPadding()
                .map_err(|e| format!("读取播放进度失败: {e}"))?;
            let avail = buf_frames.saturating_sub(padding) as usize;
            if avail == 0 {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            let chunk = avail.min(total_frames - cursor);
            let dst = render
                .GetBuffer(chunk as u32)
                .map_err(|e| format!("获取音频写入缓冲失败: {e}"))?;

            if is_float {
                let out = std::slice::from_raw_parts_mut(dst.cast::<f32>(), chunk * channels);
                out.fill(0.0);
                for i in 0..chunk {
                    let sample = cue.get(cursor + i).copied().unwrap_or(0.0);
                    let base = i * channels;
                    // Channels 1 & 2 = DualSense built-in speaker; Channels 3 & 4 = 0 (silent actuators)
                    out[base] = sample;
                    out[base + 1] = sample;
                }
            } else {
                let out = std::slice::from_raw_parts_mut(dst.cast::<i16>(), chunk * channels);
                out.fill(0);
                for i in 0..chunk {
                    let sample = cue.get(cursor + i).copied().unwrap_or(0.0);
                    let pcm = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
                    let base = i * channels;
                    out[base] = pcm;
                    out[base + 1] = pcm;
                }
            }
            render
                .ReleaseBuffer(chunk as u32, 0)
                .map_err(|e| format!("提交音频缓冲失败: {e}"))?;
            cursor += chunk;
            std::thread::sleep(Duration::from_millis(4));
        }

        // Wait until the last queued frames finish playing out of the controller speaker.
        for _ in 0..40 {
            let padding = client.GetCurrentPadding().unwrap_or(0);
            if padding == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        let _ = client.Stop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usb_audio_path_report_matches_dualsense_speaker_spec() {
        let spk = build_usb_audio_path_report(48, SpeakerPath::Speaker);
        assert_eq!(spk.len(), 48);
        assert_eq!(spk[0], 0x02);
        assert_eq!(spk[1], 0xA0); // AUDIO_CONTROL_ENABLE (0x80) | SPEAKER_VOLUME_ENABLE (0x20)
        assert_eq!(spk[2], 0x80); // AUDIO_CONTROL2_ENABLE
        assert_eq!(spk[6], 0x64); // SPEAKER_VOLUME = 100
        assert_eq!(spk[8], 0x30); // SPEAKER_OUTPUT_PATH = 3 << 4
        assert_eq!(spk[38], 0x02); // SPEAKER_PREAMP

        let jack = build_usb_audio_path_report(48, SpeakerPath::Jack);
        assert_eq!(jack[0], 0x02);
        assert_eq!(jack[1], 0x80);
        assert_eq!(jack[8], 0x00);
    }

    #[test]
    fn synth_police_radio_cue_is_bounded_and_non_silent() {
        let samples = synth_police_radio_cue(48_000, 6);
        assert!(samples.len() > 48_000);
        let peak = samples.iter().fold(0.0f32, |m, &s| m.max(s.abs()));
        assert!(peak > 0.3 && peak <= 0.96, "unexpected peak={peak}");
    }

    #[test]
    #[ignore = "requires a USB-wired PS5 DualSense controller on this machine"]
    fn live_probe_and_play_dualsense_speaker() {
        let status = inspect_dualsense_audio();
        println!("LIVE_DS_STATUS: {}", serde_json::to_string_pretty(&status).unwrap());
        let msg = test_dualsense_speaker(6).expect("DualSense speaker live playback failed");
        println!("LIVE_DS_PLAY_OK: {msg}");
    }
}
