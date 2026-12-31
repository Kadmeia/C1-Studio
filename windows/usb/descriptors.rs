// Software-only USB/IP endpoint. FFFF is a local placeholder, not an
// assigned USB vendor ID. Never use this pair for physical hardware.
const LAB: bool = cfg!(feature = "lab");
const PID: u8 = if LAB { 2 } else { 1 };
pub const DEVICE: [u8; 18] = [
    18, 1, 0x10, 1, 0, 0, 0, 64, 0xff, 0xff, PID, 0xc1, 0, 1, 1, 2, 3, 1,
];
pub const CONFIG: [u8; 100] = [
    9, 2, 100, 0, 2, 1, 0, 0x80, 25,
    // Audio Control: microphone terminal -> USB streaming terminal.
    9, 4, 0, 0, 0, 1, 1, 0, 0, 9, 0x24, 1, 0, 1, 30, 0, 1, 1, 12, 0x24, 2, 1, 1, 2, 0, 1, 0, 0, 0,
    0, 9, 0x24, 3, 2, 1, 1, 0, 1, 0,
    // Streaming alt 0 is idle. Alt 1 carries 48 samples per millisecond.
    9, 4, 1, 0, 0, 1, 2, 0, 0, 9, 4, 1, 1, 1, 1, 2, 0, 0, 7, 0x24, 1, 2, 1, 1, 0, 11, 0x24, 2, 1, 1,
    2, 16, 1, 0x80, 0xbb, 0, 9, 5, 0x81, 0x0d, 96, 0, 1, 0, 0, 7, 0x25, 1, 0, 0, 0, 0,
];
fn string(index: u8) -> Option<Vec<u8>> {
    let value = match index {
        0 => return Some(vec![4, 3, 9, 4]),
        1 => "Kadmeia",
        2 if LAB => "C1 Audio Lab",
        3 if LAB => "C1LAB0002",
        2 => "C1 Studio",
        3 => "C1STUDIO0001",
        _ => return None,
    };
    let mut bytes = vec![0, 3];
    bytes.extend(value.encode_utf16().flat_map(u16::to_le_bytes));
    bytes[0] = bytes.len() as u8;
    Some(bytes)
}

#[derive(Default)]
pub struct Control {
    pub streaming: bool,
    configured: bool,
}
impl Control {
    pub fn request(&mut self, setup: &[u8]) -> Option<Vec<u8>> {
        let &[kind, request, value, descriptor, index, _, lo, hi] = setup else {
            return None;
        };
        let mut data = match (kind, request) {
            (0x80, 6) => match descriptor {
                1 => DEVICE.to_vec(),
                2 => CONFIG.to_vec(),
                3 => string(value)?,
                _ => return None,
            },
            (0x80..=0x82, 0) => vec![0, 0],
            (0, 5) | (2, 1) => vec![],
            (0, 9) if value <= 1 => {
                self.configured = value == 1;
                self.streaming = false;
                vec![]
            }
            (0x80, 8) => vec![self.configured as u8],
            (1, 11) if index == 1 && value <= 1 => {
                self.streaming = value == 1;
                vec![]
            }
            (1, 11) if index == 0 && value == 0 => vec![],
            (0x81, 10) if index <= 1 => vec![(index == 1 && self.streaming) as u8],
            (0xa2, 0x81..=0x83) => vec![0x80, 0xbb, 0],
            (0xa2, 0x84) => vec![0, 0, 0],
            (0x22, 1) => vec![],
            _ => return None,
        };
        data.truncate(u16::from_le_bytes([lo, hi]) as usize);
        Some(data)
    }
}

#[test]
fn walk_descriptors() {
    let mut offset = 0;
    while offset < CONFIG.len() {
        let len = CONFIG[offset] as usize;
        assert!(len >= 2);
        offset += len;
    }
    assert_eq!(offset, CONFIG[2] as usize);
    let mut control = Control::default();
    assert_eq!(
        control.request(&[128, 6, 0, 2, 0, 0, 9, 0]).unwrap(),
        CONFIG[..9]
    );
    assert!(control.request(&[128, 6, 0, 6, 0, 0, 10, 0]).is_none());
    control.request(&[1, 11, 1, 0, 1, 0, 0, 0]).unwrap();
    assert!(control.streaming);
    control.request(&[1, 11, 0, 0, 1, 0, 0, 0]).unwrap();
    assert!(!control.streaming);
}
