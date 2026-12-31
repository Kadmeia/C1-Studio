use super::bus::{Bus, NAME};
use std::{ffi::c_void, ptr::null, sync::OnceLock};
#[link(name = "kernel32")]
extern "system" {
    fn CreateFileMappingA(
        file: isize,
        attrs: *const c_void,
        protect: u32,
        high: u32,
        len: u32,
        name: *const u8,
    ) -> isize;
    fn MapViewOfFile(handle: isize, access: u32, hi: u32, lo: u32, len: usize) -> *mut Bus;
    fn CloseHandle(handle: isize) -> i32;
    fn GetTickCount64() -> u64;
}
pub fn publish(samples: &[f32; 480]) {
    static LINK: OnceLock<Option<&'static Bus>> = OnceLock::new();
    let bus = LINK.get_or_init(|| unsafe {
        if cfg!(test)
            || std::env::args_os()
                .skip(1)
                .any(|a| a == "--test" || a == "--bench" || a=="--capture-test")
        {
            return None;
        }
        let size = size_of::<Bus>();
        let h = CreateFileMappingA(-1, null(), 4, 0, size as u32, NAME.as_ptr());
        if h == 0 {
            return None;
        }
        let view = MapViewOfFile(h, 2, 0, 0, size);
        // Keep the named section discoverable for OBS until process exit.
        if view.is_null() {
            CloseHandle(h);
        }
        view.as_ref()
    });
    #[cfg(feature="usb")]
    super::usb::publish(samples);
    if let Some(bus) = bus {
        bus.write(samples, unsafe { GetTickCount64() });
    }
}
