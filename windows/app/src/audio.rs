use super::*;
static FRAMES: AtomicU32 = AtomicU32::new(0);
static INPUT: AtomicU32 = AtomicU32::new(0);
fn peak(frame: &[f32; 480]) -> f32 {
    frame.iter().copied().map(f32::abs).fold(0., f32::max)
}
pub fn db(bits: u32) -> String {
    let a = f32::from_bits(bits);
    if a > 0. {
        format!("{:.1}", 20. * a.log10())
    } else {
        "−∞".into()
    }
}
// Protect low-level inputs from the denoiser's energy cutoff. Limit boost
// before a loud block and recover slowly so pauses do not pump the room tone.
struct InputGain(f32);
impl InputGain {
    fn apply(&mut self, block: &mut [f32; 480], level: f32) {
        let limit = (0.25 / level.max(1e-8)).clamp(1., 8.);
        self.0 = (self.0 + 0.006 * (limit - self.0)).min(limit);
        for s in block {
            *s = (*s * self.0).clamp(-1., 1.);
        }
    }
}
#[test]
fn gain_handles_quiet_then_loud() {
    let mut gain = InputGain(8.);
    for x in [0., 0.0001, 0.9, 0.1, 0.] {
        let mut f = [x; 480];
        gain.apply(&mut f, x);
        assert!(peak(&f) <= 1.);
        if x == 0. {
            assert_eq!(peak(&f), 0.);
        }
        if x == 0.0001 {
            assert!(peak(&f) > 0.0007);
        }
        if x == 0.9 {
            assert_eq!(peak(&f), 0.9);
        }
    }
}
pub fn check_capture() {
    let task = std::thread::Builder::new()
        .stack_size(8 << 20)
        .spawn(|| unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap();
            let result = session(0);
            CoUninitialize();
            result
        })
        .unwrap();
    sleep(Duration::from_secs(4));
    QUIT.store(true, Release);
    task.join().unwrap().unwrap();
    let n = FRAMES.load(Relaxed);
    println!(
        "processed frames {n}, input {} dBFS, output {} dBFS",
        db(INPUT.load(Relaxed)),
        db(PEAK.load(Relaxed))
    );
    assert!(n >= 48000);
}
use windows::{
    core::{Result, HSTRING, PWSTR},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName,
        Media::Audio::*,
        System::Com::{StructuredStorage::*, *},
    },
};
pub struct Device {
    pub name: String,
    pub id: String,
    pub channels: usize,
    pub kind: i32,
}
unsafe fn text(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0.cast()));
    s
}
unsafe fn enumerator() -> Result<IMMDeviceEnumerator> {
    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
}
unsafe fn describe(d: IMMDevice) -> Result<Device> {
    let store = d.OpenPropertyStore(STGM_READ)?;
    let mut v = store.GetValue(&PKEY_Device_FriendlyName)?;
    let p = PropVariantToStringAlloc(&v);
    let _ = PropVariantClear(&mut v);
    let name = text(p?);
    let id = text(d.GetId()?);
    let w: Vec<_> = name.encode_utf16().collect();
    let kind = voice::endpoint::voice_endpoint(w.as_ptr(), w.len());
    let client: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
    let fmt = client.GetMixFormat()?;
    let channels = (*fmt).nChannels as usize;
    CoTaskMemFree(Some(fmt.cast()));
    Ok(Device {
        name,
        id,
        channels,
        kind,
    })
}
pub unsafe fn devices(flow: EDataFlow) -> Vec<Device> {
    let Ok(list) = enumerator().and_then(|e| e.EnumAudioEndpoints(flow, DEVICE_STATE_ACTIVE))
    else {
        return vec![];
    };
    (0..list.GetCount().unwrap_or(0))
        .filter_map(|i| list.Item(i).and_then(|d| describe(d)).ok())
        .collect()
}
pub unsafe fn inputs() -> Vec<Device> {
    devices(eCapture)
        .into_iter()
        .filter(|d| d.kind == 0 && (1..=128).contains(&d.channels))
        .collect()
}
fn choose<'a>(ds: &'a [Device], saved: &str, default: &str) -> Option<&'a Device> {
    if !saved.is_empty() {
        return ds.iter().find(|d| d.id == saved);
    }
    ds.iter()
        .find(|d| {
            ["BEHRINGER", "USB Audio CODEC", "UMC"]
                .iter()
                .any(|s| d.name.contains(s))
        })
        .or_else(|| ds.iter().find(|d| d.id == default))
        .or_else(|| ds.first())
}
pub unsafe fn select_default() -> bool {
    devices(eCapture)
        .iter()
        .any(|d| d.kind == 2 && defaults::voice_usb_select(wide(&d.id).as_ptr()))
}
unsafe fn open(id: &str, ch: u16) -> Result<IAudioClient> {
    let d = enumerator()?.GetDevice(&HSTRING::from(id))?;
    let c: IAudioClient = d.Activate(CLSCTX_ALL, None)?;
    let format = WAVEFORMATEX {
        wFormatTag: 3,
        nChannels: ch,
        nSamplesPerSec: 48000,
        nAvgBytesPerSec: 192000 * ch as u32,
        nBlockAlign: 4 * ch,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    c.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
        900000,
        0,
        &format,
        None,
    )?;
    Ok(c)
}
struct Dsp(*mut std::ffi::c_void);
impl Drop for Dsp {
    fn drop(&mut self) {
        unsafe { voice::voice_free(self.0) }
    }
}
unsafe fn session(g: u32) -> Result<()> {
    let ds = inputs();
    let default = enumerator()?
        .GetDefaultAudioEndpoint(eCapture, eConsole)
        .and_then(|d| d.GetId())
        .map(|p| text(p))
        .unwrap_or_default();
    let Some(d) = choose(&ds, &load("Device"), &default) else {
        return Ok(());
    };
    let ch = d.channels;
    let index = (number("Channel", 127) as usize).min(ch - 1);
    let input = open(&d.id, ch as u16)?;
    let mic: IAudioCaptureClient = input.GetService()?;
    voice::voice_model(number("Model", 2));
    let ptr = voice::voice_new();
    if ptr.is_null() {
        return Ok(());
    }
    let dsp = Dsp(ptr);
    let mut frame = [0.; 480];
    let boost = load("InputBoost") != "0";
    let mut gain = InputGain(8.);
    let mut pos = 0;
    let mut tmp = vec![0.; 48000];
    let mut alive = Instant::now();
    input.Start()?;
    RUNNING.store(true, Release);
    while !QUIT.load(Acquire) && GEN.load(Acquire) == g {
        if mic.GetNextPacketSize()? == 0 {
            if alive.elapsed() > Duration::from_secs(3) {
                break;
            }
            sleep(Duration::from_millis(2));
            continue;
        }
        alive = Instant::now();
        let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
        mic.GetBuffer(&mut p, &mut n, &mut flags, None, None)?;
        let count = n as usize;
        if count > tmp.len() {
            mic.ReleaseBuffer(n)?;
            break;
        }
        if flags & 2 != 0 || p.is_null() {
            tmp[..count].fill(0.)
        } else {
            for (i, v) in tmp[..count].iter_mut().enumerate() {
                *v = *p.cast::<f32>().add(i * ch + index);
            }
        }
        mic.ReleaseBuffer(n)?;
        for &x in &tmp[..count] {
            frame[pos] = x;
            pos += 1;
            if pos < 480 {
                continue;
            }
            pos = 0;
            let level = peak(&frame);
            INPUT.fetch_max(level.to_bits(), Relaxed);
            if boost {
                gain.apply(&mut frame, level);
            }
            voice::voice_frame(dsp.0, &mut frame);
            FRAMES.fetch_add(480, Relaxed);
            PEAK.fetch_max(peak(&frame).to_bits(), Relaxed);
            wav::push(&frame);
        }
    }
    Ok(())
}
pub fn worker() {
    unsafe {
        if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
            return;
        }
        while !QUIT.load(Acquire) {
            let g = GEN.load(Acquire);
            if number("Paused", 1) == 0 {
                let _ = session(g);
            }
            RUNNING.store(false, Release);
            wav::stop();
            for _ in 0..15 {
                if QUIT.load(Acquire) || GEN.load(Acquire) != g {
                    break;
                }
                sleep(Duration::from_millis(100));
            }
        }
        CoUninitialize();
    }
}
pub unsafe fn probe() -> i32 {
    let Some(d) = devices(eCapture).into_iter().find(|d| d.kind == 2) else {
        return 1;
    };
    for role in [eConsole, eMultimedia, eCommunications] {
        let id = enumerator()
            .and_then(|e| e.GetDefaultAudioEndpoint(eCapture, role))
            .and_then(|d| d.GetId())
            .map(|p| text(p))
            .unwrap_or_default();
        println!("role {} C1={}", role.0, id == d.id);
    }
    let Ok(client) = open(&d.id, 2) else { return 2 };
    let Ok(mic) = client.GetService::<IAudioCaptureClient>() else {
        return 2;
    };
    if client.Start().is_err() {
        return 2;
    }
    let start = Instant::now();
    let mut peak = 0f32;
    let mut frames = 0;
    while start.elapsed() < Duration::from_secs(4) {
        if mic.GetNextPacketSize().unwrap_or(0) == 0 {
            sleep(Duration::from_millis(2));
            continue;
        }
        let (mut p, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
        if mic
            .GetBuffer(&mut p, &mut n, &mut flags, None, None)
            .is_err()
        {
            return 2;
        }
        if !p.is_null() && flags & 2 == 0 {
            for v in std::slice::from_raw_parts(p.cast::<f32>(), n as usize * 2) {
                peak = peak.max(v.abs());
            }
        }
        frames += n;
        if mic.ReleaseBuffer(n).is_err() {
            return 2;
        }
    }
    println!("frames {frames} peak {peak}");
    if frames == 0 {
        2
    } else if peak == 0. {
        3
    } else {
        0
    }
}
#[test]
fn selection() {
    let ds = ["Realtek", "BEHRINGER"].map(|s| Device {
        name: s.into(),
        id: s.into(),
        channels: 2,
        kind: 0,
    });
    assert_eq!(choose(&ds, "", "Realtek").unwrap().id, "BEHRINGER");
    assert_eq!(choose(&ds, "Realtek", "").unwrap().id, "Realtek");
    assert!(choose(&ds, "missing", "").is_none());
}

#[cfg(all(test, feature = "lab"))]
#[test]
#[ignore = "Private lab only. Streams physical input to the isolated test device and test OBS bus."]
fn local_physical() {
    voice::usb::voice_usb_start();
    let thread = std::thread::spawn(worker);
    sleep(Duration::from_secs(20));
    QUIT.store(true, Release);
    thread.join().unwrap();
    println!(
        "capture frames {}, input {} output {} dBFS",
        FRAMES.load(Relaxed),
        db(INPUT.load(Relaxed)),
        db(PEAK.load(Relaxed))
    );
    assert!(FRAMES.load(Relaxed) > 480000 && PEAK.load(Relaxed) > 0);
}

#[cfg(all(test, feature = "lab"))]
#[test]
#[ignore = "Local integration only. Publishes a 48 kHz mono PCM16 speech fixture to C1 and OBS."]
fn local_speech_fixture() {
    let bytes = std::fs::read(std::env::var_os("C1_TEST_WAV").expect("C1_TEST_WAV")).unwrap();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[8..16], b"WAVEfmt ");
    assert_eq!(&bytes[20..28], &[1, 0, 1, 0, 128, 187, 0, 0]);
    assert_eq!(&bytes[34..36], &[16, 0]);
    let offset = bytes.windows(4).position(|b| b == b"data").unwrap() + 8;
    let samples = &bytes[offset..];
    assert!(samples.len() >= 30 * 96000);
    voice::usb::voice_usb_start();
    voice::voice_model(0);
    let dsp = Dsp(voice::voice_new());
    let mut gain = InputGain(8.);
    let mut maximum = 0f32;
    let start = Instant::now();
    for (i, x) in samples.chunks_exact(960).take(3000).enumerate() {
        let mut f = std::array::from_fn(|k| {
            i16::from_le_bytes([x[2 * k], x[2 * k + 1]]) as f32 / 32768. * 0.02
        });
        let raw = peak(&f);
        gain.apply(&mut f, raw);
        unsafe { voice::voice_frame(dsp.0, &mut f) };
        maximum = maximum.max(peak(&f));
        sleep(
            (start + Duration::from_millis((i + 1) as u64 * 10))
                .saturating_duration_since(Instant::now()),
        );
    }
    assert!(voice::usb::voice_usb_online() && maximum > 0.01);
    println!("fixture peak {maximum}");
}
