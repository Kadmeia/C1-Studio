use std::{
    fs::{File, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        Mutex,
    },
};
pub static FAULT: AtomicBool = AtomicBool::new(false);
static WRITER: Mutex<Option<Wav>> = Mutex::new(None);
struct Wav(File, u32, bool);
pub fn paused() -> bool {
    WRITER.lock().unwrap().as_ref().is_some_and(|w| w.2)
}
pub fn toggle_pause() {
    if let Some(w) = WRITER.lock().unwrap().as_mut() {
        w.2 = !w.2;
    }
}
impl Wav {
    fn open(path: &Path) -> io::Result<Self> {
        let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
        file.write_all(&[0; 44])?;
        Ok(Self(file, 0, false))
    }
    fn push(&mut self, input: &[f32; 480]) -> io::Result<()> {
        if self.2 {
            return Ok(());
        }
        if self.1 > u32::MAX - 996 {
            return Err(io::Error::other("WAV limit"));
        }
        let mut pcm = [0; 960];
        for (pair, s) in pcm.chunks_exact_mut(2).zip(input) {
            pair.copy_from_slice(&((s.clamp(-1., 1.) * 32767.) as i16).to_le_bytes());
        }
        self.0.write_all(&pcm)?;
        self.1 += 960;
        Ok(())
    }
    fn finish(mut self) -> io::Result<()> {
        self.0.seek(SeekFrom::Start(0))?;
        for word in [
            0x46464952,
            36 + self.1,
            0x45564157,
            0x20746d66,
            16,
            65537,
            48000,
            96000,
            0x00100002,
            0x61746164,
            self.1,
        ] {
            self.0.write_all(&word.to_le_bytes())?;
        }
        self.0.flush()
    }
}
pub fn recording() -> bool {
    WRITER.lock().unwrap().is_some()
}
pub fn start(path: &Path) -> io::Result<()> {
    let mut w = WRITER.lock().unwrap();
    if w.is_none() {
        *w = Some(Wav::open(path)?);
    }
    Ok(())
}
pub fn stop() {
    if let Some(w) = WRITER.lock().unwrap().take() {
        if w.finish().is_err() {
            FAULT.store(true, Relaxed);
        }
    }
}
pub fn push(x: &[f32; 480]) {
    let mut w = WRITER.lock().unwrap();
    if let Some(f) = w.as_mut() {
        if f.push(x).is_err() {
            let _ = w.take().unwrap().finish();
            FAULT.store(true, Relaxed);
        }
    }
}
pub fn check() {
    let path = std::env::temp_dir().join(format!("c1-check-{}.wav", std::process::id()));
    let mut w = Wav::open(&path).unwrap();
    assert!(Wav::open(&path).is_err());
    w.push(&[0.5; 480]).unwrap();
    w.finish().unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(bytes.len(), 1004);
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(&bytes[40..44], &960u32.to_le_bytes());
    assert_eq!(&bytes[44..46], &16383i16.to_le_bytes());
}
#[test]
fn wave() {
    check()
}

#[test]
fn pause_resume_and_stop() {
    let path = std::env::temp_dir().join(format!("c1-pause-{}.wav", std::process::id()));
    start(&path).unwrap();
    push(&[0.5; 480]);
    toggle_pause();
    assert!(paused() && recording());
    push(&[0.; 480]);
    toggle_pause();
    push(&[-0.5; 480]);
    toggle_pause();
    stop();
    assert!(!paused() && !recording());
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    assert_eq!(bytes.len(), 1964);
    assert_eq!(&bytes[40..44], &1920u32.to_le_bytes());
    assert_eq!(&bytes[1004..1006], &(-16383i16).to_le_bytes());
}
