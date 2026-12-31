#![windows_subsystem = "windows"]
mod audio;
mod defaults;
mod tray;
mod wav;
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicBool, AtomicU32, Ordering::*},
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows_sys::Win32::{
    Foundation::*,
    System::{LibraryLoader::*, Registry::*, Threading::*},
    UI::{Shell::*, WindowsAndMessaging::*},
};
#[link(name = "user32")]
extern "system" {
    fn RegisterHotKey(h: HWND, id: i32, modifiers: u32, key: u32) -> i32;
    fn UnregisterHotKey(h: HWND, id: i32) -> i32;
}
static HOTKEY: AtomicBool = AtomicBool::new(false);
static QUIT: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);
static PEAK: AtomicU32 = AtomicU32::new(0);
static GEN: AtomicU32 = AtomicU32::new(0);
static SELECT: AtomicU32 = AtomicU32::new(0);
const KEY: &str = r"Software\C1Studio";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "C1 Studio";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}
fn read(key: &str, k: &str) -> String {
    unsafe {
        let mut buf = [0u16; 4096];
        let mut n = 8192;
        if RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(k).as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            buf.as_mut_ptr().cast(),
            &mut n,
        ) == 0
        {
            String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)])
        } else {
            String::new()
        }
    }
}
fn load(k: &str) -> String {
    read(KEY, k)
}
fn number(k: &str, max: i32) -> i32 {
    load(k).parse::<i32>().unwrap_or(0).clamp(0, max)
}
fn set(key: &str, k: &str, v: &str) {
    unsafe {
        let s = wide(v);
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(k).as_ptr(),
            REG_SZ,
            s.as_ptr().cast(),
            (s.len() * 2) as u32,
        );
    }
}
fn save(k: &str, v: impl ToString) {
    set(KEY, k, &v.to_string());
}
fn startup(enabled: bool) {
    if let Ok(path) = std::env::current_exe() {
        let value = format!("\"{}\" --silent", path.display());
        if enabled {
            set(RUN, NAME, &value);
        } else if read(RUN, NAME).eq_ignore_ascii_case(&value) {
            unsafe {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr());
            }
        }
    }
}
fn configure() {
    voice::voice_profile(number("Mode", 3));
    voice::room::voice_dry_room((load("Dry") != "0") as i32);
}
fn check(bench: bool) {
    unsafe {
        wav::check();
        for i in 1..=2 {
            voice::voice_model(i);
            let p = voice::voice_new();
            assert!(!p.is_null());
            assert_eq!(voice::voice_deep_status(), 2 - i);
            let start = Instant::now();
            let mut peak = 0f32;
            for k in 0..200 {
                voice::voice_profile(k / 50);
                let mut x = std::array::from_fn(|j| voice::test_vowel(j + 480 * k as usize));
                voice::voice_frame(p, &mut x);
                for v in x {
                    assert!(v.is_finite() && v.abs() <= 0.881);
                    peak = peak.max(v.abs());
                }
            }
            if bench {
                println!(
                    "model {i}: {:.3} ms/frame",
                    start.elapsed().as_secs_f64() * 5.
                );
            }
            assert!(peak > 0.01);
            assert_eq!(voice::voice_deep_status(), 2 - i);
            voice::voice_free(p);
        }
    }
}
fn main() {
    unsafe {
        let mut arg = std::env::args().nth(1).unwrap_or_default();
        if arg == "--remove-startup" {
            startup(false);
            return;
        }
        if arg == "--first-run" {
            startup(true);
            arg = std::env::args().nth(2).unwrap_or_default();
        }
        if matches!(arg.as_str(), "--test" | "--bench") {
            check(arg == "--bench");
            return;
        }
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().unwrap();
        if arg == "--probe" {
            std::process::exit(audio::probe())
        }
        if arg == "--devices" {
            for d in audio::inputs() {
                println!("{} ({})", d.name, d.channels);
            }
            return;
        }
        if arg == "--capture-test" {
            configure();
            audio::check_capture();
            return;
        }
        let preview = arg == "--tray-test";
        let class = wide(if preview { "C1TrayTest" } else { "C1Studio3" });
        let single = CreateMutexW(
            null(),
            0,
            wide(if preview {
                r"Local\C1TrayTest"
            } else {
                r"Local\C1Studio3"
            })
            .as_ptr(),
        );
        if single.is_null() {
            return;
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let h = FindWindowW(class.as_ptr(), wide(NAME).as_ptr());
            if !h.is_null() && (arg.is_empty() || arg == "--set-microphone") {
                let mut pid = 0;
                GetWindowThreadProcessId(h, &mut pid);
                AllowSetForegroundWindow(pid);
                PostMessageW(h, WM_APP + if arg.is_empty() { 2 } else { 3 }, 0, 0);
            }
            return;
        }
        let inst = GetModuleHandleW(null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(tray::proc),
            hInstance: inst,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let h = CreateWindowExW(
            0,
            class.as_ptr(),
            wide(NAME).as_ptr(),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        assert!(!h.is_null());
        configure();
        let added = tray::notify(h, NIM_ADD);
        if preview {
            assert!(added);
            assert!(tray::test_menu(h));
            tray::notify(h, NIM_DELETE);
            DestroyWindow(h);
            return;
        }
        voice::usb::voice_usb_start();
        if arg == "--set-microphone" {
            SELECT.store(30, Release);
        }
        // Ctrl + Alt + R, ignore repeats.
        HOTKEY.store(RegisterHotKey(h, 1, 0x4003, 0x52) != 0, Relaxed);
        SetTimer(h, 1, 1000, None);
        let worker = std::thread::Builder::new()
            .stack_size(8 << 20)
            .spawn(audio::worker)
            .unwrap();
        if arg.is_empty() {
            PostMessageW(h, WM_APP + 2, 0, 0);
        }
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        QUIT.store(true, Release);
        if HOTKEY.load(Relaxed) {
            UnregisterHotKey(h, 1);
        }
        let _ = worker.join();
        wav::stop();
        tray::notify(h, NIM_DELETE);
        CloseHandle(single);
        CoUninitialize();
    }
}
