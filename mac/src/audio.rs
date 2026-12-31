use super::{ns, text, Id};
use crossbeam_channel::{bounded, Sender};
use std::{
    ffi::c_void,
    path::Path,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicU32, Ordering::*},
        Arc,
    },
};
use voice::{voice_frame, voice_free, voice_new};

type Ptr = *mut c_void;
type Addr = [u32; 3];
fn addr(key: &[u8; 4]) -> Addr {
    [u32::from_be_bytes(*key), u32::from_be_bytes(*b"glob"), 0]
}
#[link(name = "CoreAudio", kind = "framework")]
extern "C" {
    fn AudioObjectGetPropertyData(
        d: u32,
        a: &Addr,
        n: u32,
        q: *const c_void,
        size: &mut u32,
        out: Ptr,
    ) -> i32;
    fn AudioObjectSetPropertyData(
        d: u32,
        a: &Addr,
        n: u32,
        q: *const c_void,
        size: u32,
        data: *const u32,
    ) -> i32;
}
unsafe fn read<T: Default>(d: u32, k: &[u8; 4]) -> T {
    let mut v = T::default();
    let mut size = std::mem::size_of::<T>() as u32;
    if AudioObjectGetPropertyData(d, &addr(k), 0, null(), &mut size, (&mut v as *mut T).cast()) == 0
    {
        v
    } else {
        T::default()
    }
}
unsafe fn string(d: u32, k: &[u8; 4]) -> String {
    let v = read::<usize>(d, k) as Id;
    if v.is_null() {
        return String::new();
    }
    let s = text(v);
    let _: () = msg_send![v, release];
    s.trim().into()
}
unsafe fn channels(d: u32, scope: &[u8; 4]) -> u32 {
    let mut a = addr(b"slay");
    a[1] = u32::from_be_bytes(*scope);
    let mut v = [0u64; 257];
    let mut n = std::mem::size_of_val(&v) as u32;
    if AudioObjectGetPropertyData(d, &a, 0, null(), &mut n, v.as_mut_ptr().cast()) != 0 {
        return 0;
    }
    (0..(v[0] as u32 as usize).min(128))
        .map(|i| v[1 + 2 * i] as u32)
        .sum()
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Device {
    pub id: u32,
    pub name: String,
    pub uid: String,
    pub count: u32,
    pub preferred: bool,
}
pub unsafe fn current() -> u32 {
    read(1, b"dIn ")
}
pub unsafe fn output() -> u32 {
    read(1, b"dOut")
}
pub unsafe fn set_input(d: u32) -> bool {
    d != 0 && AudioObjectSetPropertyData(1, &addr(b"dIn "), 0, null(), 4, &d) == 0
}
const C1_UID: &str = "io.github.Kadmeia.C1Studio.Microphone";
fn select_sink(slot: &mut Option<Device>, dev: Device) {
    if dev.uid == C1_UID {
        *slot = Some(dev)
    }
}
pub unsafe fn devices() -> (Vec<Device>, Option<Device>) {
    let mut ids = [0u32; 512];
    let mut n = 2048;
    let mut list = vec![];
    let mut sink = None;
    if AudioObjectGetPropertyData(
        1,
        &addr(b"dev#"),
        0,
        null(),
        &mut n,
        ids.as_mut_ptr().cast(),
    ) == 0
    {
        for &id in ids.iter().take(n as usize / 4) {
            let count = channels(id, b"inpt");
            if !(1..=128).contains(&count) {
                continue;
            }
            let uid = string(id, b"uid ");
            if uid.is_empty() {
                continue;
            }
            let name = string(id, b"lnam");
            let upper = name.to_uppercase();
            let preferred = string(id, b"lmak").to_uppercase().contains("BEHRINGER")
                || [
                    "BEHRINGER",
                    "USB AUDIO CODEC",
                    "UMC",
                    "U-PHORIA",
                    "X AIR",
                    "XR18",
                    "X-USB",
                    "X-LIVE",
                    "X32",
                    "UCA222",
                    "UCA202",
                ]
                .iter()
                .any(|k| upper.starts_with(k));
            let dev = Device {
                id,
                name,
                uid,
                count,
                preferred,
            };
            if dev.uid == C1_UID {
                if count == 2 && channels(id, b"outp") == 2 {
                    select_sink(&mut sink, dev);
                }
                continue;
            }
            if matches!(
                &read::<u32>(id, b"tran").to_be_bytes(),
                b"bltn"
                    | b"usb "
                    | b"blue"
                    | b"blea"
                    | b"pci "
                    | b"thun"
                    | b"1394"
                    | b"ccwd"
                    | b"ccwl"
                    | b"eavb"
            ) {
                list.push(dev)
            }
        }
    }
    (list, sink)
}
#[repr(C)]
struct Format {
    rate: f64,
    fields: [u32; 8],
}
#[repr(C)]
struct Buffer {
    capacity: u32,
    data: *mut f32,
    size: u32,
}
type Buf = *mut Buffer;
#[link(name = "AudioToolbox", kind = "framework")]
extern "C" {
    fn AudioQueueNewInput(
        f: &Format,
        cb: unsafe extern "C" fn(Ptr, Ptr, Buf, Ptr, u32, Ptr),
        ctx: Ptr,
        run: Ptr,
        mode: Ptr,
        flags: u32,
        out: &mut Ptr,
    ) -> i32;
    fn AudioQueueNewOutput(
        f: &Format,
        cb: unsafe extern "C" fn(Ptr, Ptr, Buf),
        ctx: Ptr,
        run: Ptr,
        mode: Ptr,
        flags: u32,
        out: &mut Ptr,
    ) -> i32;
    fn AudioQueueSetProperty(q: Ptr, key: u32, v: &Id, n: u32) -> i32;
    fn AudioQueueAllocateBuffer(q: Ptr, size: u32, b: &mut Buf) -> i32;
    fn AudioQueueEnqueueBuffer(q: Ptr, b: Buf, n: u32, p: Ptr) -> i32;
    fn AudioQueueStart(q: Ptr, t: Ptr) -> i32;
    fn AudioQueueDispose(q: Ptr, stop: u8) -> i32;
}
fn format(c: u32) -> Format {
    Format {
        rate: 48000.,
        fields: [u32::from_be_bytes(*b"lpcm"), 9, 4 * c, 1, 4 * c, c, 32, 0],
    }
}
fn ok(e: i32) -> Result<(), i32> {
    if e == 0 {
        Ok(())
    } else {
        Err(e)
    }
}
unsafe fn prepare(q: Ptr, uid: &str, width: u32, out: bool) -> Result<(), i32> {
    ok(AudioQueueSetProperty(
        q,
        u32::from_be_bytes(*b"aqcd"),
        &ns(uid),
        8,
    ))?;
    let size = 1920 * width;
    for _ in 0..3 {
        let mut b = null_mut();
        ok(AudioQueueAllocateBuffer(q, size, &mut b))?;
        if out {
            (*b).data.write_bytes(0, size as usize / 4);
            (*b).size = size;
        }
        ok(AudioQueueEnqueueBuffer(q, b, 0, null_mut()))?;
    }
    Ok(())
}
type Frame = [f32; 480];
// A bounded queue keeps file I/O and header finalization off the audio callback.
enum Event {
    Audio(u32, Frame),
    End,
}
struct Bus {
    r: AtomicU32,
    w: AtomicU32,
    ring: Vec<AtomicU32>,
    played: AtomicU32,
    peak: AtomicU32,
    frames: AtomicU32,
    state: AtomicU32,
    blocks: AtomicU32,
    fault: AtomicU32,
    tx: Sender<Event>,
}
impl Bus {
    fn write(&self, x: &Frame) {
        let w = self.w.load(Relaxed);
        if w.wrapping_sub(self.r.load(Acquire)) < 15000 {
            for (i, v) in x.iter().enumerate() {
                self.ring[(w as usize + i) & 16383].store(v.to_bits(), Relaxed)
            }
            self.w.store(w.wrapping_add(480), Release);
        }
        let id = self.state.load(SeqCst);
        if id != 0 {
            if self.tx.try_send(Event::Audio(id, *x)).is_err() {
                self.fault.store(1, Relaxed)
            } else {
                self.blocks.fetch_add(1, Relaxed);
            }
        }
    }
    fn pull(&self, y: &mut [f32]) {
        let mut r = self.r.load(Relaxed);
        let mut n = self.w.load(Acquire).wrapping_sub(r);
        if n > 3360 {
            r = r.wrapping_add(n - 1440);
            n = 1440
        }
        let take = match n {
            0..=479 => 0,
            480..=959 => 479,
            960..=1920 => 480,
            _ => 481,
        };
        let get = |j: usize| f32::from_bits(self.ring[(r as usize + j) & 16383].load(Relaxed));
        for (i, p) in y.chunks_exact_mut(2).enumerate() {
            let v = if take == 0 {
                0.
            } else {
                let t = i as f32 * (take - 1) as f32 / 479.;
                let j = t as usize;
                let v = get(j);
                v + (get((j + 1).min(take - 1)) - v) * (t - j as f32)
            };
            p.fill(v)
        }
        self.r.store(r.wrapping_add(take as u32), Release);
        self.played.fetch_add(1, Relaxed);
    }
}
struct Input {
    bus: Arc<Bus>,
    width: usize,
    ch: usize,
    pos: usize,
    frame: Frame,
    dsp: Ptr,
}
impl Input {
    unsafe fn feed(&mut self, s: &[f32]) {
        for p in s.chunks_exact(self.width) {
            let x = p[self.ch];
            self.frame[self.pos] = x;
            self.pos += 1;
            if self.pos == 480 {
                self.pos = 0;
                self.bus.peak.fetch_max(
                    self.frame
                        .iter()
                        .fold(0f32, |a, b| a.max(b.abs()))
                        .to_bits(),
                    Relaxed,
                );
                voice_frame(self.dsp, &mut self.frame);
                self.bus.write(&self.frame);
                self.bus.frames.fetch_add(1, Release);
            }
        }
    }
}
unsafe extern "C" fn input(ctx: Ptr, q: Ptr, b: Buf, _: Ptr, _: u32, _: Ptr) {
    let x = &mut *ctx.cast::<Input>();
    x.feed(std::slice::from_raw_parts(
        (*b).data,
        (*b).size as usize / 4,
    ));
    AudioQueueEnqueueBuffer(q, b, 0, null_mut());
}
unsafe extern "C" fn play(ctx: Ptr, q: Ptr, b: Buf) {
    let bus = &*ctx.cast::<Bus>();
    bus.pull(std::slice::from_raw_parts_mut((*b).data, 960));
    (*b).size = 3840;
    AudioQueueEnqueueBuffer(q, b, 0, null_mut());
}
pub struct Session {
    input: Ptr,
    out: Ptr,
    ctx: *mut Input,
    bus: Arc<Bus>,
    rx: crossbeam_channel::Receiver<Event>,
    serial: u32,
    writer: Option<std::thread::JoinHandle<bool>>,
    pub mic: Device,
    pub sink: Option<Device>,
    pub running: bool,
}
impl Session {
    pub fn mock() -> Self {
        Self::new(
            Device {
                count: 1,
                ..Default::default()
            },
            0,
            None,
        )
    }
    fn new(mic: Device, ch: u32, sink: Option<Device>) -> Self {
        let (tx, rx) = bounded(256);
        let bus = Arc::new(Bus {
            tx,
            ring: (0..16384).map(|_| AtomicU32::new(0)).collect(),
            r: 0.into(),
            w: 0.into(),
            played: 0.into(),
            frames: 0.into(),
            peak: 0.into(),
            blocks: 0.into(),
            state: 0.into(),
            fault: 0.into(),
        });
        let ctx = Box::into_raw(Box::new(Input {
            bus: bus.clone(),
            width: mic.count as usize,
            ch: ch.min(mic.count - 1) as usize,
            pos: 0,
            frame: [0.; 480],
            dsp: voice_new(),
        }));
        Self {
            input: null_mut(),
            out: null_mut(),
            ctx,
            bus,
            rx,
            serial: 0,
            writer: None,
            mic,
            sink,
            running: false,
        }
    }
    pub unsafe fn start(mic: Device, ch: u32, sink: Option<Device>) -> Result<Self, i32> {
        let mut s = Self::new(mic, ch, sink);
        if let Some(b) = &s.sink {
            ok(AudioQueueNewOutput(
                &format(2),
                play,
                Arc::as_ptr(&s.bus) as Ptr,
                null_mut(),
                null_mut(),
                0,
                &mut s.out,
            ))?;
            prepare(s.out, &b.uid, 2, true)?;
        }
        ok(AudioQueueNewInput(
            &format(s.mic.count),
            input,
            s.ctx.cast(),
            null_mut(),
            null_mut(),
            0,
            &mut s.input,
        ))?;
        prepare(s.input, &s.mic.uid, s.mic.count, false)?;
        ok(AudioQueueStart(s.input, null_mut()))?;
        Ok(s)
    }
    pub fn progress(&self) -> (u32, u32) {
        (self.bus.frames.load(Acquire), self.bus.played.load(Acquire))
    }
    pub fn ready(&mut self) -> Result<bool, i32> {
        let (n, p) = self.progress();
        if self.out.is_null() {
            return Ok(n > 0);
        }
        if !self.running && n >= 2 {
            ok(unsafe { AudioQueueStart(self.out, null_mut()) })?;
            self.running = true
        }
        Ok(p > 0)
    }
    pub fn peak(&self) -> f32 {
        f32::from_bits(self.bus.peak.swap(0, Relaxed))
    }
    pub fn record(&mut self, path: &Path) -> std::io::Result<()> {
        if self.recording() {
            return Err(std::io::Error::other("already recording"));
        }
        let mut wav = super::wav::Wav::open(path)?;
        self.serial = self.serial.wrapping_add(1).max(1);
        let id = self.serial;
        let rx = self.rx.clone();
        let bus = self.bus.clone();
        bus.blocks.store(0, Relaxed);
        bus.fault.store(0, Relaxed);
        self.writer = Some(std::thread::Builder::new().spawn(move || {
            while let Ok(Event::Audio(g, x)) = rx.recv() {
                if g == id && bus.fault.load(Relaxed) == 0 && wav.push(&x).is_err() {
                    bus.fault.store(1, Relaxed)
                }
            }
            wav.finish().is_ok() && bus.fault.load(Relaxed) == 0
        })?);
        self.bus.state.store(id, SeqCst);
        Ok(())
    }
    pub fn failed(&self) -> bool {
        self.bus.fault.load(Relaxed) != 0
    }
    pub fn recording(&self) -> bool {
        self.writer.is_some()
    }
    pub fn paused(&self) -> bool {
        self.recording() && self.bus.state.load(SeqCst) == 0
    }
    pub fn seconds(&self) -> u32 {
        self.bus.blocks.load(Relaxed) / 100
    }
    pub fn pause(&self) {
        if self.recording() {
            self.bus
                .state
                .store(if self.paused() { self.serial } else { 0 }, SeqCst)
        }
    }
    pub fn stop(&mut self) -> bool {
        self.bus.state.store(0, SeqCst);
        if let Some(w) = self.writer.take() {
            let _ = self.bus.tx.send(Event::End);
            return w.join().unwrap_or(false);
        }
        true
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            for q in [self.input, self.out] {
                if !q.is_null() {
                    AudioQueueDispose(q, 1);
                }
            }
            self.stop();
            let x = Box::from_raw(self.ctx);
            voice_free(x.dsp);
        }
    }
}
pub fn test() {
    let c1 = Device {
        uid: C1_UID.into(),
        name: "C1 Studio".into(),
        ..Default::default()
    };
    // A user-renamed input must never receive the processed microphone signal.
    let other = Device { uid: "other".into(), ..c1.clone() };
    let mut selected = None;
    select_sink(&mut selected, other.clone());
    assert!(selected.is_none());
    select_sink(&mut selected, c1.clone());
    select_sink(&mut selected, other);
    assert_eq!(selected, Some(c1));
    println!("PASS only the built-in C1 microphone UID is selected");
    for c in [1, 2, 4, 8, 16, 32, 64, 128] {
        let mut s = Session::new(
            Device {
                count: c,
                ..Default::default()
            },
            c - 1,
            None,
        );
        let mut samples = vec![0.0; 480 * c as usize];
        let mut y = [0.; 960];
        let mut peak = 0f32;
        for t in 0..80 {
            for (i, f) in samples.chunks_exact_mut(c as usize).enumerate() {
                f.fill(0.7);
                f[c as usize - 1] = if t < 20 {
                    0.
                } else {
                    voice::test_vowel(i + 480 * (t - 20))
                }
            }
            unsafe { (*s.ctx).feed(&samples) };
            s.bus.pull(&mut y);
            for p in y.chunks_exact(2) {
                assert!(p[0].is_finite() && p[0] == p[1]);
                if t < 20 {
                    assert_eq!(p[0], 0.)
                }
                peak = peak.max(p[0].abs())
            }
        }
        assert!(peak > 0.01);
        let path = std::env::temp_dir().join(format!("c1-{}-{c}.wav", std::process::id()));
        s.record(&path).unwrap();
        for i in 0..201 {
            if i == 50 || i == 150 || i == 200 {
                s.pause()
            }
            unsafe { (*s.ctx).feed(&samples) };
            s.bus.pull(&mut y)
        }
        assert_eq!(s.progress(), (281, 281));
        assert!(s.paused() && s.seconds() == 1 && s.stop());
        let b = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!(b.len(), 96044);
        assert_eq!(&b[40..44], &96000u32.to_le_bytes());
    }
    println!("PASS: 1..128 channels, stereo, continuous output during WAV pause, resume, stop, 48 kHz PCM");
}
