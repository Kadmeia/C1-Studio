use std::{
    fs::{File, OpenOptions},
    io::{self, Seek, SeekFrom, Write},
    path::Path,
};
pub struct Wav(File, u32);
impl Wav {
    pub fn open(path: &Path) -> io::Result<Self> {
        let mut file = OpenOptions::new().create_new(true).write(true).open(path)?;
        file.write_all(&[0; 44])?;
        Ok(Self(file, 0))
    }
    pub fn push(&mut self, input: &[f32; 480]) -> io::Result<()> {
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
    pub fn finish(mut self) -> io::Result<()> {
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
