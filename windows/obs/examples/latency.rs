use std::time::{Duration, Instant};
use windows::{
    core::{Result, HSTRING},
    Win32::{Media::Audio::*, System::Com::*},
};
struct Input {
    client: IAudioClient,
    reader: IAudioCaptureClient,
    values: Vec<f32>,
    start: Option<Instant>,
    right_peak: f32,
}
impl Input {
    unsafe fn open(dev: IMMDevice) -> Result<Self> {
        let client: IAudioClient = dev.Activate(CLSCTX_ALL, None)?;
        let fmt = WAVEFORMATEX {
            wFormatTag: 3,
            nChannels: 2,
            nSamplesPerSec: 48000,
            nAvgBytesPerSec: 384000,
            nBlockAlign: 8,
            wBitsPerSample: 32,
            cbSize: 0,
        };
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
            900000,
            0,
            &fmt,
            None,
        )?;
        let reader = client.GetService()?;
        Ok(Self {
            client,
            reader,
            values: vec![],
            start: None,
            right_peak: 0.,
        })
    }
    unsafe fn drain(&mut self) -> Result<()> {
        while self.reader.GetNextPacketSize()? > 0 {
            let (mut ptr, mut n, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.reader
                .GetBuffer(&mut ptr, &mut n, &mut flags, None, None)?;
            // USB and physical drivers can report unrelated clock origins.
            self.start.get_or_insert_with(Instant::now);
            if flags & 2 != 0 || ptr.is_null() {
                self.values.resize(self.values.len() + n as usize, 0.0);
            } else {
                for pair in
                    std::slice::from_raw_parts(ptr.cast::<f32>(), 2 * n as usize).chunks_exact(2)
                {
                    self.right_peak = self.right_peak.max(pair[1].abs());
                }
                self.values.extend(
                    std::slice::from_raw_parts(ptr.cast::<f32>(), 2 * n as usize)
                        .iter()
                        .step_by(2)
                        .copied(),
                );
            }
            self.reader.ReleaseBuffer(n)?;
        }
        Ok(())
    }
}
fn main() -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        for role in [eConsole, eMultimedia, eCommunications] {
            let name = e.GetDefaultAudioEndpoint(eCapture, role)?.GetId()?;
            println!(
                "capture role {} {}",
                role.0,
                name.to_string().unwrap_or_default()
            );
            CoTaskMemFree(Some(name.0.cast()));
        }
        let id = HSTRING::from(
            std::env::args()
                .nth(1)
                .expect("capture endpoint ID")
                .to_ascii_lowercase(),
        );
        let mut raw = Input::open(e.GetDevice(&id)?)?;
        let mut processed = Input::open(e.GetDefaultAudioEndpoint(eCapture, eCommunications)?)?;
        raw.client.Start()?;
        processed.client.Start()?;
        let t = Instant::now();
        while t.elapsed() < Duration::from_secs(5) {
            raw.drain()?;
            processed.drain()?;
            std::thread::sleep(Duration::from_millis(2));
        }
        raw.client.Stop()?;
        processed.client.Stop()?;
        println!(
            "raw L/R peak {} {}",
            raw.values.iter().copied().map(f32::abs).fold(0., f32::max),
            raw.right_peak
        );
        println!(
            "samples {} {}, processed peak {}",
            raw.values.len(),
            processed.values.len(),
            processed
                .values
                .iter()
                .copied()
                .map(f32::abs)
                .fold(0., f32::max)
        );
        if raw.values.len().min(processed.values.len()) < 220000 {
            return Ok(());
        }
        for second in 1..4 {
            let mut best = (0f64, 0);
            for lag in (0..12000).step_by(4) {
                let (mut xy, mut xx, mut yy) = (0., 0., 0.);
                for i in (second * 48000..(second + 1) * 48000).step_by(12) {
                    let x = raw.values[i] as f64;
                    let y = processed.values[i + lag] as f64;
                    xy += x * y;
                    xx += x * x;
                    yy += y * y;
                }
                let score = xy.abs() / (xx * yy).sqrt();
                if score > best.0 {
                    best = (score, lag)
                }
            }
            if best.0 < 0.3 {
                println!("insufficient correlation {:.3}", best.0);
                continue;
            }
            println!(
                "correlation {:.3}, approximate delay {:.2} ms",
                best.0,
                best.1 as f64 / 48.
                    + (processed.start.unwrap().duration_since(t).as_secs_f64()
                        - raw.start.unwrap().duration_since(t).as_secs_f64())
                        * 1000.
            );
        }
        Ok(())
    }
}
