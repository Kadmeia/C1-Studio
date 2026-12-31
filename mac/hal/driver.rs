// Fixed 48 kHz stereo loopback. ABI defined by Apple's AudioServerPlugIn.h.
// There is one process-lifetime instance. No file, network or microphone access.
use std::{
    ffi::c_void,
    ptr,
    sync::atomic::{AtomicU32, AtomicU64, Ordering::*},
};
type P = *mut c_void;
type A = *const [u32; 3];
#[repr(C)]
struct Bytes([u8; 16]);
#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFUUIDGetUUIDBytes(u: P) -> Bytes;
    fn CFStringCreateWithBytes(a: P, s: *const u8, n: isize, encoding: u32, external: u8) -> P;
    fn CFEqual(a: P, b: P) -> u8;
    fn CFRelease(s: P);
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut [u32; 2]) -> i32;
}
const NIL: P = ptr::null_mut();
const fn tag(x: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*x)
}
const BAD: i32 = tag(b"!siz") as i32;
const UNKNOWN: i32 = tag(b"who?") as i32;
const NO: i32 = tag(b"unop") as i32;
const UID: &str = "io.github.Kadmeia.C1Studio.Microphone";
const RATE: f64 = 48000.;
const PERIOD: u32 = 512;
static REFS: AtomicU32 = AtomicU32::new(1);
static USERS: AtomicU32 = AtomicU32::new(0);
static ORIGIN: AtomicU64 = AtomicU64::new(0);
static TICKS: AtomicU64 = AtomicU64::new(0);
static ACTIVE: [AtomicU32; 2] = [const { AtomicU32::new(1) }; 2];
#[repr(transparent)]
struct Table<const N: usize>([*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}
// Order is the AudioServerPlugInDriverInterface vtable, including IUnknown.
static API: Table<23> = Table([
    ptr::null(),
    query as _,
    retain as _,
    release as _,
    init as _,
    create as _,
    destroy as _,
    client as _,
    client as _,
    change as _,
    change as _,
    has as _,
    settable as _,
    size as _,
    get as _,
    set as _,
    start as _,
    stop as _,
    clock as _,
    will as _,
    boundary as _,
    process as _,
    boundary as _,
]);
static INSTANCE: Table<1> = Table([API.0.as_ptr().cast()]);
fn instance() -> P {
    INSTANCE.0.as_ptr() as P
}
#[no_mangle]
pub unsafe extern "C" fn C1Factory(_: P, kind: P) -> P {
    if kind.is_null()
        || CFUUIDGetUUIDBytes(kind).0 != 0x443abab8e7b3491ab985beb9187030dbu128.to_be_bytes()
    {
        return NIL;
    }
    retain(NIL);
    instance()
}
unsafe extern "C" fn query(_: P, i: Bytes, out: *mut P) -> i32 {
    if out.is_null() {
        return -1;
    }
    *out = NIL;
    if !matches!(
        u128::from_be_bytes(i.0),
        0xeea5773dcc4349f18e008f96e7d23b17 | 0xc000000000000046
    ) {
        return 0x80004002u32 as i32;
    }
    retain(NIL);
    *out = instance();
    0
}
extern "C" fn retain(_: P) -> u32 {
    REFS.fetch_add(1, Relaxed).wrapping_add(1)
}
extern "C" fn release(_: P) -> u32 {
    REFS.try_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(1)))
        .unwrap_or(1)
        .saturating_sub(1)
}
unsafe extern "C" fn init(_: P, _: P) -> i32 {
    let mut t = [0; 2];
    if mach_timebase_info(&mut t) != 0 || t.contains(&0) {
        return NO;
    }
    TICKS.store((1e9 * t[1] as f64 / t[0] as f64 / RATE).to_bits(), Release);
    ORIGIN.store(mach_absolute_time(), Release);
    0
}
extern "C" fn create(_: P, _: P, _: P, _: P) -> i32 {
    NO
}
extern "C" fn destroy(_: P, _: u32) -> i32 {
    NO
}
extern "C" fn client(_: P, _: u32, _: P) -> i32 {
    0
}
extern "C" fn change(_: P, _: u32, _: u64, _: P) -> i32 {
    NO
}
unsafe fn string(s: &str) -> P {
    CFStringCreateWithBytes(NIL, s.as_ptr(), s.len() as isize, 0x08000100, 0)
}
enum Value {
    Word(u32),
    Text(&'static str),
    Ids([u32; 2], usize),
    Rate,
    Range,
    Format(bool),
    Translate,
}
use Value::*;
fn prop(id: u32, a: [u32; 3]) -> Option<Value> {
    let k = &a[0].to_be_bytes();
    let scope = &a[1].to_be_bytes();
    if !(1..=4).contains(&id) {
        return None;
    }
    Some(match (id, k) {
        (_, b"bcls") => Word(tag(b"aobj")),
        (_, b"clas") => Word(tag(match id {
            1 => b"aplg",
            2 => b"adev",
            _ => b"astr",
        })),
        (_, b"stdv") => Word(if id == 1 {
            0
        } else if id == 2 {
            1
        } else {
            2
        }),
        (_, b"lmak") => Text("C1 Studio"),
        (_, b"lnam") => Text(match id {
            3 => "C1 Studio Input",
            4 => "C1 Studio Output",
            _ => "C1 Studio",
        }),
        (_, b"cust") | (1, b"box#" | b"clk#") | (2, b"ctrl") | (3 | 4, b"ownd") => Ids([0, 0], 0),
        (1, b"piid") => Text("io.github.Kadmeia.C1Studio.HAL"),
        (1, b"rsrc") => Text(""),
        (1, b"uidd") => Translate,
        (1, b"uidb" | b"uidc") => Word(0),
        (1, b"ownd" | b"dev#") | (2, b"akin") => Ids([2, 0], 1),
        (2, b"ownd" | b"stm#") => match scope {
            b"inpt" => Ids([3, 0], 1),
            b"outp" => Ids([4, 0], 1),
            b"glob" => Ids([3, 4], 2),
            _ => return None,
        },
        (2, b"uid ") => Text(UID),
        (2, b"muid") => Text("C1-Stereo-48k"),
        (2, b"tran") => Word(tag(b"virt")),
        (2, b"clkd" | b"hidn" | b"saft" | b"sflt") | (2..=4, b"ltnc") => Word(0),
        (2, b"livn" | b"cstb") => Word(1),
        (2, b"dflt") => Word((scope == b"inpt") as u32),
        (2, b"goin") => Word((USERS.load(Acquire) > 0) as u32),
        (2, b"ring") => Word(PERIOD),
        (2, b"nsrt") => Rate,
        (2, b"nsr#") => Range,
        (2, b"dch2") => Ids([1, 2], 2),
        (3 | 4, b"sact") => Word(ACTIVE[(id - 3) as usize].load(Acquire)),
        (3 | 4, b"sdir") => Word((id == 3) as u32),
        (3 | 4, b"schn") => Word(1),
        (3 | 4, b"term") => Word(tag(if id == 3 { b"micr" } else { b"line" })),
        (3 | 4, b"sfmt" | b"pft ") => Format(false),
        (3 | 4, b"sfma" | b"pfta") => Format(true),
        _ => return None,
    })
}
impl Value {
    fn len(&self) -> u32 {
        match self {
            Word(_) | Translate => 4,
            Text(_) | Rate => 8,
            Range => 16,
            Ids(_, n) => 4 * (*n as u32),
            Format(false) => 40,
            Format(true) => 56,
        }
    }
}
unsafe extern "C" fn has(_: P, d: u32, _: i32, a: A) -> u8 {
    (!a.is_null() && prop(d, *a).is_some()) as u8
}
unsafe extern "C" fn settable(p: P, d: u32, pid: i32, a: A, out: *mut u8) -> i32 {
    if out.is_null() || has(p, d, pid, a) == 0 {
        return UNKNOWN;
    }
    *out = ((*a)[0] == tag(b"sact")) as u8;
    0
}
unsafe extern "C" fn size(_: P, d: u32, _: i32, a: A, _: u32, _: P, out: *mut u32) -> i32 {
    if a.is_null() || out.is_null() {
        return BAD;
    }
    let Some(v) = prop(d, *a) else { return UNKNOWN };
    *out = v.len();
    0
}
unsafe extern "C" fn get(
    _: P,
    d: u32,
    _: i32,
    a: A,
    qn: u32,
    q: P,
    n: u32,
    len: *mut u32,
    out: P,
) -> i32 {
    if a.is_null() || len.is_null() {
        return BAD;
    }
    *len = 0;
    let Some(v) = prop(d, *a) else { return UNKNOWN };
    let mut bytes = v.len();
    if matches!(v, Ids(..)) {
        bytes = bytes.min(n / 4 * 4)
    }
    if bytes == 0 {
        return 0;
    }
    if n < bytes || out.is_null() {
        return BAD;
    }
    match v {
        Word(x) => out.cast::<u32>().write_unaligned(x),
        Translate => {
            if qn != 8 || q.is_null() {
                return BAD;
            }
            let other = q.cast::<P>().read_unaligned();
            let uid = string(UID);
            let found = !other.is_null() && CFEqual(other, uid) != 0;
            CFRelease(uid);
            out.cast::<u32>().write_unaligned(if found { 2 } else { 0 })
        }
        Text(s) => out.cast::<P>().write_unaligned(string(s)),
        Ids(ids, _) => {
            ptr::copy_nonoverlapping(ids.as_ptr().cast::<u8>(), out.cast(), bytes as usize)
        }
        Rate => out.cast::<f64>().write_unaligned(RATE),
        Range => out.cast::<[f64; 2]>().write_unaligned([RATE; 2]),
        Format(_) => {
            let fmt = [
                RATE.to_bits(),
                tag(b"lpcm") as u64 | (9u64 << 32),
                8 | (1 << 32),
                8 | (2 << 32),
                32,
                RATE.to_bits(),
                RATE.to_bits(),
            ];
            ptr::copy_nonoverlapping(fmt.as_ptr().cast::<u8>(), out.cast(), bytes as usize);
        }
    }
    *len = bytes;
    0
}
unsafe extern "C" fn set(_: P, d: u32, _: i32, a: A, _: u32, _: P, n: u32, data: P) -> i32 {
    if a.is_null() || data.is_null() {
        return BAD;
    }
    if !(3..=4).contains(&d) || (*a)[0] != tag(b"sact") {
        return NO;
    }
    if n != 4 {
        return BAD;
    }
    ACTIVE[(d - 3) as usize].store((data.cast::<u32>().read_unaligned() != 0) as u32, Release);
    0
}
extern "C" fn start(_: P, _: u32, _: u32) -> i32 {
    USERS.fetch_add(1, AcqRel);
    0
}
extern "C" fn stop(_: P, _: u32, _: u32) -> i32 {
    if USERS.try_update(AcqRel, Acquire, |n| n.checked_sub(1)) == Ok(1) {
        for slot in &RING {
            slot.0.store(0, Release)
        }
    }
    0
}
unsafe extern "C" fn clock(
    _: P,
    _: u32,
    _: u32,
    sample: *mut f64,
    host: *mut u64,
    seed: *mut u64,
) -> i32 {
    if sample.is_null() || host.is_null() || seed.is_null() {
        return BAD;
    }
    let t = f64::from_bits(TICKS.load(Acquire));
    if t <= 0. {
        return NO;
    }
    let base = ORIGIN.load(Acquire);
    *sample = ((mach_absolute_time().saturating_sub(base) as f64 / t) / (PERIOD as f64)).floor()
        * PERIOD as f64;
    *host = base.saturating_add((*sample * t) as u64);
    *seed = 1;
    0
}
unsafe extern "C" fn will(_: P, _: u32, _: u32, op: u32, yes: *mut u8, inplace: *mut u8) -> i32 {
    if !yes.is_null() {
        *yes = (op == tag(b"read") || op == tag(b"rite")) as u8
    }
    if !inplace.is_null() {
        *inplace = 1
    }
    0
}
extern "C" fn boundary(_: P, _: u32, _: u32, _: u32, _: u32, _: P) -> i32 {
    0
}
// AudioTimeStamp is 64 bytes on both supported macOS architectures.
#[repr(C)]
struct Stamp {
    sample: f64,
    rest: [u64; 7],
}
#[repr(C)]
struct Cycle {
    counter: u64,
    nominal: u32,
    now: Stamp,
    input: Stamp,
    output: Stamp,
}
const CAP: usize = 32768;
struct Slot(AtomicU64, AtomicU64);
static RING: [Slot; CAP] = [const { Slot(AtomicU64::new(0), AtomicU64::new(0)) }; CAP];
unsafe extern "C" fn process(
    _: P,
    _: u32,
    stream: u32,
    _: u32,
    op: u32,
    count: u32,
    cycle: *const Cycle,
    data: P,
    _: P,
) -> i32 {
    if cycle.is_null() || data.is_null() {
        return BAD;
    }
    let read = op == tag(b"read") && stream == 3;
    if !read && !(op == tag(b"rite") && stream == 4) {
        return NO;
    }
    let start = if read {
        (*cycle).input.sample
    } else {
        (*cycle).output.sample
    } as i64;
    let enabled = ACTIVE[0].load(Acquire) != 0 && ACTIVE[1].load(Acquire) != 0;
    for i in 0..count as usize {
        let frame = start.wrapping_add(i as i64) as u64;
        let slot = &RING[frame as usize & (CAP - 1)];
        let key = frame.wrapping_add(1);
        let p = data.cast::<u64>().add(i);
        if read {
            let mut x = 0;
            if enabled && key != 0 && slot.0.load(SeqCst) == key {
                let y = slot.1.load(SeqCst);
                if slot.0.load(SeqCst) == key {
                    x = y
                }
            }
            p.write_unaligned(x);
        } else {
            slot.0.store(0, SeqCst);
            slot.1
                .store(if enabled { p.read_unaligned() } else { 0 }, SeqCst);
            slot.0.store(key, SeqCst)
        }
    }
    0
}
