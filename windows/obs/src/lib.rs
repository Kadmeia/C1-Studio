#[path = "../../bus.rs"]
mod bus;
use std::{
    ffi::{c_char, c_void},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread,
    time::Duration,
};
use windows::{
    core::{Result, PCSTR},
    Win32::{
        Media::Audio::*,
        System::{Com::*, Memory::*, SystemInformation::GetTickCount64},
    },
};

// libobs 33.0.3, x64: obs_source_audio and mandatory prefix of obs_source_info.
#[repr(C)]
struct Packet {
    planes: [*const f32; 8],
    frames: u32,
    speakers: u32,
    format: u32,
    rate: u32,
    timestamp: u64,
}
#[repr(C)]
struct Source {
    id: *const c_char,
    kind: u32,
    flags: u32,
    name: extern "C" fn(*mut c_void) -> *const c_char,
    create: extern "C" fn(*mut c_void, usize) -> *mut Worker,
    destroy: unsafe extern "C" fn(*mut Worker),
    // OBS also reads version before copying the size-delimited prefix.
    reserved: [u64; 256],
}
#[link(name = "obs", kind = "raw-dylib")]
extern "C" {
    fn obs_register_source_s(info: *const Source, bytes: usize);
    fn obs_source_output_audio(source: usize, packet: *const Packet);
    fn os_gettime_ns() -> u64;
    fn blog(level: i32, fmt: *const c_char, ...);
}

struct Worker {
    stop: Arc<AtomicBool>,
    handle: thread::JoinHandle<()>,
}
impl Worker {
    fn spawn(source: usize, desktop: bool) -> *mut Self {
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let task = thread::Builder::new().spawn(move || unsafe {
            if desktop {
                if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                    return;
                }
                while !flag.load(Ordering::Acquire) {
                    if let Err(e) = loopback(source, &flag) {
                        blog(200, c"[C1] loopback error %x".as_ptr(), e.code().0);
                        for _ in 0..20 {
                            if flag.load(Ordering::Acquire) {
                                break;
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                }
                CoUninitialize();
            } else {
                microphone(source, &flag)
            }
        });
        match task {
            Ok(handle) => Box::into_raw(Box::new(Self { stop, handle })),
            Err(_) => std::ptr::null_mut(),
        }
    }
}
unsafe extern "C" fn destroy(ptr: *mut Worker) {
    if !ptr.is_null() {
        let worker = Box::from_raw(ptr);
        worker.stop.store(true, Ordering::Release);
        let _ = worker.handle.join();
    }
}

unsafe fn send(source: usize, data: &[f32], channels: u32, rate: u32, pts: u64) {
    let mut packet = Packet {
        planes: [std::ptr::null(); 8],
        frames: data.len() as u32 / channels,
        speakers: channels,
        format: 4,
        rate,
        timestamp: pts,
    };
    packet.planes[0] = data.as_ptr();
    obs_source_output_audio(source, &packet);
}
unsafe fn microphone(source: usize, stop: &AtomicBool) {
    let mut last = 0;
    let mut received = 0;
    let mut next = 0;
    let mut logged = false;
    while !stop.load(Ordering::Acquire) {
        let Ok(h) = OpenFileMappingA(FILE_MAP_READ.0, false, PCSTR(bus::NAME.as_ptr())) else {
            thread::sleep(Duration::from_millis(100));
            continue;
        };
        let view = MapViewOfFile(h, FILE_MAP_READ, 0, 0, size_of::<bus::Bus>());

        let Some(link) = view.Value.cast::<bus::Bus>().as_ref() else {
            let _ = windows::Win32::Foundation::CloseHandle(h);
            return;
        };
        loop {
            if stop.load(Ordering::Acquire) {
                break;
            }
            let now = GetTickCount64();
            if let Some(samples) = link.read(&mut last, now) {
                if now.saturating_sub(received) > 1000 {
                    logged = false;
                }
                received = now;
                if !logged && samples.iter().any(|v| v.abs() > 1e-6) {
                    blog(300, c"[C1] microphone signal received at 48000 Hz".as_ptr());
                    logged = true;
                }
                let time = os_gettime_ns();
                if time.abs_diff(next) > 50_000_000 {
                    next = time;
                }
                send(source, &samples, 1, 48000, next);
                next += 10_000_000;
            } else {
                thread::sleep(Duration::from_millis(2));
            }
        }
        let _ = UnmapViewOfFile(view);
        let _ = windows::Win32::Foundation::CloseHandle(h);
    }
}

unsafe fn loopback(source: usize, stop: &AtomicBool) -> Result<()> {
    let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let endpoint = e.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = endpoint.Activate(CLSCTX_ALL, None)?;
    let fmt = client.GetMixFormat()?;
    let channels = (*fmt).nChannels as u32;
    let rate = (*fmt).nSamplesPerSec;
    let float = (*fmt).wFormatTag == 3
        || ((*fmt).wFormatTag == 65534 && (*fmt).cbSize >= 22 && {
            let subtype = (*fmt.cast::<WAVEFORMATEXTENSIBLE>()).SubFormat;
            subtype.to_u128()
        }
            == 0x0000000300000010800000aa00389b71);
    let valid = float
        && (*fmt).wBitsPerSample == 32
        && (1..=2).contains(&channels)
        && (*fmt).nBlockAlign as u32 == channels * 4;
    let result = client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK,
        0,
        0,
        fmt,
        None,
    );
    CoTaskMemFree(Some(fmt.cast()));
    result?;
    if !valid {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_INVALIDARG,
        ));
    }
    let mic: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    blog(300, c"[C1] desktop loopback started %u Hz".as_ptr(), rate);
    let mut logged = false;
    let mut silence = Vec::<f32>::new();
    while !stop.load(Ordering::Acquire) {
        if mic.GetNextPacketSize()? == 0 {
            thread::sleep(Duration::from_millis(3));
            continue;
        }
        let mut data = std::ptr::null_mut();
        let (mut count, mut flags, mut stamp) = (0, 0, 0);
        mic.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut stamp))?;
        let len = count as usize * channels as usize;
        let samples = if flags & 2 != 0 || data.is_null() {
            silence.resize(len, 0.);
            &silence[..]
        } else {
            std::slice::from_raw_parts(data.cast::<f32>(), len)
        };
        if !logged && samples.iter().any(|v| v.abs() > 1e-6) {
            blog(300, c"[C1] desktop signal received".as_ptr());
            logged = true;
        }
        send(
            source,
            samples,
            channels,
            rate,
            if flags & 4 == 0 && stamp > 0 {
                stamp * 100
            } else {
                os_gettime_ns()
            },
        );
        mic.ReleaseBuffer(count)?;
    }
    client.Stop()
}

#[no_mangle]
pub extern "C" fn obs_module_set_pointer(_: usize) {}
#[no_mangle]
pub extern "C" fn obs_module_ver() -> u32 {
    (33 << 24) | 3
}
#[no_mangle]
pub extern "C" fn obs_module_load() -> bool {
    extern "C" fn mic_name(_: *mut c_void) -> *const c_char {
        c"C1 Studio".as_ptr()
    }
    extern "C" fn desk_name(_: *mut c_void) -> *const c_char {
        c"C1 Studio Desktop".as_ptr()
    }
    extern "C" fn mic(_: *mut c_void, s: usize) -> *mut Worker {
        Worker::spawn(s, false)
    }
    extern "C" fn desk(_: *mut c_void, s: usize) -> *mut Worker {
        Worker::spawn(s, true)
    }
    let mut info = Source {
        id: c"c1_studio_mic".as_ptr(),
        kind: 0,
        flags: 2,
        name: mic_name,
        create: mic,
        destroy,
        reserved: [0; 256],
    };
    unsafe {
        obs_register_source_s(&info, std::mem::offset_of!(Source, reserved));
    }
    info.id = c"c1_studio_desktop".as_ptr();
    info.name = desk_name;
    info.create = desk;
    unsafe {
        obs_register_source_s(&info, std::mem::offset_of!(Source, reserved));
    }
    true
}
