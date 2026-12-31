use std::{ffi::c_void, ptr::null_mut};
#[link(name = "ole32")]
extern "system" {
    fn CoCreateInstance(
        c: *const u128,
        o: usize,
        ctx: u32,
        i: *const u128,
        p: *mut *mut *mut usize,
    ) -> i32;
}
// IPolicyConfig (undocumented). Caller has initialized COM and enumerated
// the active capture device. Only invoked following a one-time setup choice.
#[no_mangle]
pub unsafe extern "C" fn voice_usb_select(id: *const u16) -> bool {
    if id.is_null() {
        return false;
    }
    let cls = u128::from_le_bytes([
        0x9c, 0xf9, 0x0a, 0x87, 0x1d, 0x17, 0x9e, 0x4f, 0xaf, 0x0d, 0xe6, 0x3d, 0xf4, 0x0c, 0x2b,
        0xc9,
    ]);
    let iid = u128::from_le_bytes([
        0x50, 0x9f, 0x67, 0xf8, 0x0a, 0x85, 0xcf, 0x41, 0x9c, 0x72, 0x43, 0x0f, 0x29, 0x02, 0x90,
        0xc8,
    ]);
    let mut p = null_mut();
    if CoCreateInstance(&cls, 0, 1, &iid, &mut p) < 0 || p.is_null() {
        return false;
    }
    let set: extern "system" fn(*mut c_void, *const u16, i32) -> i32 =
        std::mem::transmute(*(*p).add(13));
    let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*(*p).add(2));
    let ok = (0..3).all(|i| set(p.cast(), id, i) >= 0);
    release(p.cast());
    ok
}
