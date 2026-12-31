#[cfg(windows)]
mod descriptors;
use descriptors::{Control, DEVICE};
use std::{
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};
fn word(bytes: &[u8], i: usize) -> u32 {
    u32::from_be_bytes(bytes[i..i + 4].try_into().unwrap())
}
fn put(bytes: &mut [u8], i: usize, n: u32) {
    bytes[i..i + 4].copy_from_slice(&n.to_be_bytes());
}
fn invalid() -> io::Error {
    io::ErrorKind::InvalidData.into()
}

fn handshake(stream: &mut TcpStream, bus: &[u8; 32]) -> io::Result<()> {
    let mut request = [0; 40];
    stream.read_exact(&mut request)?;
    if request[..8] != [1, 17, 128, 3, 0, 0, 0, 0] || request[8..] != bus[..] {
        return Err(invalid());
    }
    let mut reply = [0; 320];
    reply[..4].copy_from_slice(&[1, 17, 0, 3]);
    reply[8..18].copy_from_slice(b"/c1/studio");
    reply[264..296].copy_from_slice(bus);
    put(&mut reply, 296, 1);
    put(&mut reply, 300, 1);
    put(&mut reply, 304, 2); // USB_SPEED_FULL
    for i in 0..3 {
        reply[308 + i * 2] = DEVICE[9 + i * 2];
        reply[309 + i * 2] = DEVICE[8 + i * 2];
    }
    reply[317..].copy_from_slice(&[1, 1, 2]);
    stream.write_all(&reply)
}

fn serve(mut stream: TcpStream, bus: &[u8; 32], mut fill: impl FnMut(&mut [u8])) -> io::Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(Duration::from_secs(2)))?;
    stream.set_write_timeout(Some(Duration::from_secs(2)))?;
    handshake(&mut stream, bus)?;
    #[cfg(all(windows, not(test)))]
    local::connected();
    stream.set_read_timeout(None)?;
    let mut device = Control::default();
    let mut deadline = Instant::now();
    let mut payload = Vec::new();
    let mut iso = Vec::new();
    loop {
        let mut req = [0; 48];
        stream.read_exact(&mut req)?;
        let mut reply = [0; 48];
        reply[4..8].copy_from_slice(&req[4..8]);
        if word(&req, 0) == 2 {
            put(&mut reply, 0, 4);
            stream.write_all(&reply)?;
            continue;
        }
        if word(&req, 0) != 1 {
            return Err(invalid());
        }
        let input = word(&req, 12) == 1;
        let endpoint = word(&req, 16);
        let length = word(&req, 24) as usize;
        let packets = word(&req, 32) as i32;
        if length > 131072 || !(-1..=1024).contains(&packets) {
            return Err(invalid());
        }
        payload.clear();
        if !input {
            payload.resize(length, 0);
            stream.read_exact(&mut payload)?;
            payload.clear();
        }
        iso.resize(packets.max(0) as usize * 16, 0);
        stream.read_exact(&mut iso)?;
        put(&mut reply, 0, 3);
        reply[28..36].copy_from_slice(&req[28..36]);
        match endpoint {
            0 if iso.is_empty() => {
                if let Some(mut data) = device.request(&req[40..]) {
                    data.truncate(length);
                    if input {
                        payload = data
                    }
                    put(
                        &mut reply,
                        24,
                        if input { payload.len() } else { length } as u32,
                    );
                } else {
                    put(&mut reply, 20, (-32i32) as u32);
                }
            }
            1 if input && packets > 0 => {
                let mut total = 0;
                for packet in iso.chunks_exact_mut(16) {
                    let len = word(packet, 4).min(96) & !1;
                    if word(packet, 0).saturating_add(len) as usize > length {
                        return Err(invalid());
                    }
                    total += len;
                    put(packet, 8, len);
                    put(packet, 12, 0);
                }
                if total as usize > length {
                    return Err(invalid());
                }
                payload.resize(total as usize, 0);
                let now = Instant::now();
                if now.saturating_duration_since(deadline) > Duration::from_millis(30) {
                    deadline = now
                }
                deadline += Duration::from_millis(packets as u64);
                thread::sleep(deadline.saturating_duration_since(Instant::now()));
                if device.streaming {
                    fill(&mut payload);
                }
                put(&mut reply, 24, total);
            }
            _ => return Err(invalid()),
        }
        stream.write_all(&reply)?;
        stream.write_all(&payload)?;
        stream.write_all(&iso)?;
    }
}

#[cfg(windows)]
mod local {
    use super::*;
    use crate::bus::Bus;
    use std::{
        os::windows::process::CommandExt,
        process::{Command, Stdio},
        sync::{
            atomic::{AtomicBool, Ordering},
            OnceLock,
        },
    };
    static ONLINE: AtomicBool = AtomicBool::new(false);
    #[cfg(not(test))]
    pub(super) fn connected() {
        ONLINE.store(true, Ordering::Relaxed);
    }
    static AUDIO: OnceLock<Box<Bus>> = OnceLock::new();
    #[link(name = "kernel32")]
    extern "system" {
        fn GetTickCount64() -> u64;
    }
    #[link(name = "bcrypt")]
    extern "system" {
        fn BCryptGenRandom(h: usize, out: *mut u8, n: u32, flags: u32) -> i32;
    }
    pub fn publish(samples: &[f32; 480]) {
        if let Some(bus) = AUDIO.get() {
            bus.write(samples, unsafe { GetTickCount64() });
        }
    }
    #[no_mangle]
    pub extern "C" fn voice_usb_online() -> bool {
        ONLINE.load(Ordering::Relaxed)
    }

    #[no_mangle]
    pub extern "C" fn voice_usb_start() {
        // Process-local, all-zero initial atomic counters and samples.
        if AUDIO
            .set(unsafe { Box::new_zeroed().assume_init() })
            .is_err()
        {
            return;
        }
        thread::spawn(|| loop {
            let _ = attach();
            ONLINE.store(false, Ordering::Relaxed);
            thread::sleep(Duration::from_secs(4));
        });
    }
    fn attach() -> io::Result<()> {
        let path = std::path::PathBuf::from(std::env::var_os("ProgramFiles").ok_or_else(invalid)?)
            .join("USBip/usbip.exe");
        if !path.is_file() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let mut random = [0; 14];
        if unsafe { BCryptGenRandom(0, random.as_mut_ptr(), 14, 2) } != 0 {
            return Err(invalid());
        }
        let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let mut bus = [0; 32];
        bus[..token.len()].copy_from_slice(token.as_bytes());
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port().to_string();
        listener.set_nonblocking(true)?;
        let mut child = Command::new(path)
            .args([
                "--tcp-port",
                &port,
                "attach",
                "--once",
                "-r",
                "127.0.0.1",
                "-b",
                &token,
            ])
            .creation_flags(0x08000000)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let timeout = Instant::now() + Duration::from_secs(8);
        let stream = loop {
            if let Ok((stream, _)) = listener.accept() {
                break stream;
            }
            if child.try_wait()?.is_some() {
                return Err(invalid());
            }
            if Instant::now() > timeout {
                let _ = child.kill();
                let _ = child.wait();
                return Err(io::ErrorKind::TimedOut.into());
            }
            thread::sleep(Duration::from_millis(10));
        };
        drop(listener);
        let mut cursor = 0;
        let mut frame = [0.; 480];
        let mut pos = 480;
        let mut last_packet = Instant::now();
        serve(stream, &bus, move |output| {
            if last_packet.elapsed() > Duration::from_millis(100) {
                pos = 480;
                cursor = 0;
            }
            last_packet = Instant::now();
            for sample in output.chunks_exact_mut(2) {
                if pos == 480 {
                    frame = AUDIO
                        .get()
                        .and_then(|b| b.read(&mut cursor, unsafe { GetTickCount64() }))
                        .unwrap_or([0.; 480]);
                    pos = 0;
                }
                sample
                    .copy_from_slice(&((frame[pos].clamp(-1., 1.) * 32767.) as i16).to_le_bytes());
                pos += 1;
            }
        })
    }
}
#[cfg(windows)]
pub use local::{publish,voice_usb_start,voice_usb_online};

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_wrong_bus_before_sending_audio() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let mut request = [43; 40];
        request[..8].copy_from_slice(&[1, 17, 128, 3, 0, 0, 0, 0]);
        client.write_all(&request).unwrap();
        let result = serve(server, &[42; 32], |_| panic!("audio before import"));
        assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(client.read(&mut [0; 1]).unwrap(), 0);
    }
    #[test]
    fn local_audio_and_stop() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(2)))
            .unwrap();
        let (server, _) = listener.accept().unwrap();
        let task = thread::spawn(move || serve(server, &[42; 32], |buf| buf.fill(7)));
        let mut import = [42; 40];
        import[..8].copy_from_slice(&[1, 17, 128, 3, 0, 0, 0, 0]);
        client.write_all(&import).unwrap();
        let mut dev = [0; 320];
        client.read_exact(&mut dev).unwrap();
        assert_eq!(dev[308..312], [0xff, 0xff, 0xc1, if cfg!(feature = "lab") { 2 } else { 1 }]);
        for alt in [1, 0] {
            let mut command = [0; 48];
            put(&mut command, 0, 1);
            command[40..].copy_from_slice(&[1, 11, alt, 0, 1, 0, 0, 0]);
            client.write_all(&command).unwrap();
            let mut response = [0; 48];
            client.read_exact(&mut response).unwrap();
            assert_eq!(word(&response, 20), 0);
            command[40..].fill(0);
            put(&mut command, 12, 1);
            put(&mut command, 16, 1);
            put(&mut command, 24, 96);
            put(&mut command, 32, 1);
            client.write_all(&command).unwrap();
            let mut iso = [0; 16];
            put(&mut iso, 4, 96);
            client.write_all(&iso).unwrap();
            let mut transfer = [0; 160];
            client.read_exact(&mut transfer).unwrap();
            assert_eq!(word(&transfer, 24), 96);
            assert_eq!(word(&transfer, 152), 96);
            assert_eq!(transfer[48..144], [alt * 7; 96]);
        }
        drop(client);
        assert!(task.join().unwrap().is_err());
    }
}
