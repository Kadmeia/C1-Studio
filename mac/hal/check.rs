// Standalone Core Foundation host. Read the actual plug-in vtable via CFPlugIn,
// independent of the Rust implementation in driver.rs.
use std::{ffi::c_void, mem::size_of, ptr::null_mut};
type P = *mut c_void;
const NIL: P = null_mut();
#[repr(C)]
struct Uuid([u8; 16]);
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFURLCreateFromFileSystemRepresentation(a: P, s: *const u8, len: isize, dir: u8) -> P;
    fn CFPlugInCreate(a: P, url: P) -> P;
    fn CFUUIDCreateFromUUIDBytes(a: P, u: Uuid) -> P;
    fn CFPlugInFindFactoriesForPlugInTypeInPlugIn(kind: P, plugin: P) -> P;
    fn CFArrayGetCount(a: P) -> isize;
    fn CFArrayGetValueAtIndex(a: P, i: isize) -> P;
    fn CFPlugInInstanceCreate(a: P, f: P, kind: P) -> P;
    fn CFStringCreateWithCString(a: P, s: *const i8, encoding: u32) -> P;
    fn CFEqual(a: P, b: P) -> u8;
    fn CFRelease(obj: P);
}
#[repr(C)]
struct Api {
    reserved: P,
    query: unsafe extern "C" fn(P, Uuid, *mut P) -> i32,
    retain: P,
    release: unsafe extern "C" fn(P) -> u32,
    init: unsafe extern "C" fn(P, P) -> i32,
    devices: [P; 6],
    has: unsafe extern "C" fn(P, u32, i32, *const [u32; 3]) -> u8,
    settable: P,
    size: unsafe extern "C" fn(P, u32, i32, *const [u32; 3], u32, P, *mut u32) -> i32,
    get: unsafe extern "C" fn(P, u32, i32, *const [u32; 3], u32, P, u32, *mut u32, P) -> i32,
    set: P,
    start: unsafe extern "C" fn(P, u32, u32) -> i32,
    stop: unsafe extern "C" fn(P, u32, u32) -> i32,
    clock: unsafe extern "C" fn(P, u32, u32, *mut f64, *mut u64, *mut u64) -> i32,
    will: P,
    begin: P,
    process: unsafe extern "C" fn(P, u32, u32, u32, u32, u32, *const Cycle, P, P) -> i32,
    end: P,
}
#[repr(C)]
#[derive(Default)]
struct Cycle {
    header: [u64; 2],
    now: [u64; 8],
    input: [u64; 8],
    output: [u64; 8],
    ticks: [f64; 2],
}
fn tag(v: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*v)
}
unsafe fn property<T: Default>(
    driver: P,
    api: &Api,
    id: u32,
    key: &[u8; 4],
    scope: &[u8; 4],
    qual: P,
) -> T {
    let addr = [tag(key), tag(scope), 0];
    let mut size = 0;
    let n = if qual.is_null() { 0 } else { 8 };
    assert_eq!((api.has)(driver, id, 0, &addr), 1);
    assert_eq!((api.size)(driver, id, 0, &addr, n, qual, &mut size), 0);
    assert_eq!(size as usize, size_of::<T>());
    let mut out = T::default();
    assert_eq!(
        (api.get)(
            driver,
            id,
            0,
            &addr,
            n,
            qual,
            size,
            &mut size,
            (&mut out as *mut T).cast()
        ),
        0
    );
    assert_eq!(size as usize, size_of::<T>());
    out
}
fn main() {
    unsafe {
        let path = std::env::args().nth(1).unwrap();
        let url =
            CFURLCreateFromFileSystemRepresentation(NIL, path.as_ptr(), path.len() as isize, 1);
        let plugin = CFPlugInCreate(NIL, url);
        assert!(!plugin.is_null());
        let kind = CFUUIDCreateFromUUIDBytes(
            NIL,
            Uuid(0x443abab8e7b3491ab985beb9187030dbu128.to_be_bytes()),
        );
        let factories = CFPlugInFindFactoriesForPlugInTypeInPlugIn(kind, plugin);
        assert!(!factories.is_null() && CFArrayGetCount(factories) == 1);
        let d = CFPlugInInstanceCreate(NIL, CFArrayGetValueAtIndex(factories, 0), kind);
        assert!(!d.is_null());
        let api = &**d.cast::<*const Api>();
        let mut iface = NIL;
        assert_eq!(
            (api.query)(
                d,
                Uuid(0xeea5773dcc4349f18e008f96e7d23b17u128.to_be_bytes()),
                &mut iface
            ),
            0
        );
        assert_eq!(iface, d);
        let mut host = [0usize; 5];
        assert_eq!((api.init)(d, host.as_mut_ptr().cast()), 0);
        assert_eq!(property::<u32>(d, api, 1, b"dev#", b"glob", NIL), 2);
        let mut uid = property::<usize>(d, api, 2, b"uid ", b"glob", NIL) as P;
        let expected = CFStringCreateWithCString(
            NIL,
            c"io.github.Kadmeia.C1Studio.Microphone".as_ptr(),
            0x08000100,
        );
        assert_ne!(CFEqual(uid, expected), 0);
        assert_eq!(
            property::<u32>(d, api, 1, b"uidd", b"glob", (&mut uid as *mut P).cast()),
            2
        );
        CFRelease(uid);
        CFRelease(expected);
        for (scope, id) in [(b"inpt", 3), (b"outp", 4)] {
            assert_eq!(property::<u32>(d, api, 2, b"stm#", scope, NIL), id);
            let fmt = property::<[u32; 10]>(d, api, id, b"pft ", b"glob", NIL);
            assert_eq!(
                fmt,
                [
                    0,
                    (48000f64.to_bits() >> 32) as u32,
                    tag(b"lpcm"),
                    9,
                    8,
                    1,
                    8,
                    2,
                    32,
                    0
                ]
            );
        }
        assert_eq!((api.start)(d, 2, 1), 0);
        let (mut time, mut host, mut seed) = (0., 0, 0);
        assert_eq!((api.clock)(d, 2, 1, &mut time, &mut host, &mut seed), 0);
        assert!(host > 0 && seed == 1);
        let mut cycle = Cycle::default();
        let mut src: [f32; 2048] = std::array::from_fn(|i| (i as f32 - 1024.) / 1024.);
        let mut dst = [0f32; 2048];
        for i in 0..200 {
            cycle.output[0] = ((i * 1024) as f64).to_bits();
            cycle.input[0] = cycle.output[0];
            assert_eq!(
                (api.process)(
                    d,
                    2,
                    4,
                    1,
                    tag(b"rite"),
                    1024,
                    &cycle,
                    src.as_mut_ptr().cast(),
                    NIL
                ),
                0
            );
            assert_eq!(
                (api.process)(
                    d,
                    2,
                    3,
                    1,
                    tag(b"read"),
                    1024,
                    &cycle,
                    dst.as_mut_ptr().cast(),
                    NIL
                ),
                0
            );
            assert_eq!(dst, src);
            cycle.input[0] = ((i * 1024 + 32768) as f64).to_bits();
            assert_eq!(
                (api.process)(
                    d,
                    2,
                    3,
                    1,
                    tag(b"read"),
                    1024,
                    &cycle,
                    dst.as_mut_ptr().cast(),
                    NIL
                ),
                0
            );
            assert_eq!(dst, [0.; 2048]);
        }
        assert_eq!((api.stop)(d, 2, 1), 0);
        (api.release)(d);
        (api.release)(d);
        println!("PASS Rust HAL host: CFPlugIn, UID, stereo Float32 48 kHz, 204800 frames and stale data");
    }
}
