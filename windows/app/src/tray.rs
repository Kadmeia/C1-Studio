use super::*;
use std::{
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
fn routed() -> bool {
    voice::usb::voice_usb_online()
}
fn status() -> String {
    if number("Paused", 1) > 0 {
        return "Обработка выключена".into();
    }
    if !RUNNING.load(Acquire) {
        return "Ожидание микрофона".into();
    }
    format!(
        "{}{} · {}",
        if wav::paused() {
            "Ⅱ WAV · "
        } else if wav::recording() {
            "● REC · "
        } else {
            ""
        },
        if routed() { NAME } else { "OBS / WAV" },
        if voice::voice_deep_status() == 1 {
            "DPDFNet8 HR"
        } else {
            "RNNoise"
        }
    )
}
pub unsafe fn notify(h: HWND, action: u32) -> bool {
    let mut icon = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: h,
        uID: 1,
        uFlags: NIF_ICON | NIF_TIP | NIF_MESSAGE,
        uCallbackMessage: WM_APP + 1,
        hIcon: LoadIconW(GetModuleHandleW(null()), 1usize as _),
        ..Default::default()
    };
    for (d, c) in icon.szTip.iter_mut().take(127).zip(
        format!(
            "{NAME} · {} · {} дБFS",
            status(),
            audio::db(PEAK.swap(0, Relaxed))
        )
        .encode_utf16(),
    ) {
        *d = c;
    }
    Shell_NotifyIconW(action, &icon) != 0 && !icon.hIcon.is_null()
}
unsafe fn item(m: HMENU, id: usize, label: &str, checked: bool, enabled: bool) {
    AppendMenuW(
        m,
        (if checked { MF_CHECKED } else { 0 }) | (if enabled { 0 } else { MF_GRAYED }),
        id,
        wide(&label.replace('&', "&&")).as_ptr(),
    );
}
unsafe fn sub(m: HMENU, x: HMENU, label: &str, enabled: bool) {
    AppendMenuW(
        m,
        MF_POPUP | if enabled { 0 } else { MF_GRAYED },
        x as usize,
        wide(label).as_ptr(),
    );
}
unsafe fn build(ds: &[audio::Device]) -> HMENU {
    let m = CreatePopupMenu();
    let free = !wav::recording();
    item(
        m,
        0,
        &format!("C1 STUDIO 1.0   ·   {}", status()),
        false,
        false,
    );
    if RUNNING.load(Acquire) {
        let hum = voice::room::voice_room(1);
        item(
            m,
            0,
            &format!(
                "Фон {} дБFS{}",
                voice::room::voice_room(0),
                if hum > 0 {
                    format!(" · гул {hum} Гц")
                } else {
                    String::new()
                }
            ),
            false,
            false,
        );
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    item(m, 0, "Голос", false, false);
    for (i, s) in ["Естественный", "Диктор", "Подкаст", "Стрим"]
        .iter()
        .enumerate()
    {
        item(m, 10 + i, s, i as i32 == number("Mode", 3), true);
    }
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    let models = CreatePopupMenu();
    for (i, s) in ["Автоматически", "DPDFNet8 HR", "RNNoise"]
        .iter()
        .enumerate()
    {
        item(models, 20 + i, s, i as i32 == number("Model", 2), true);
    }
    sub(m, models, "Шумоподавление", free);
    item(
        m,
        38,
        "Усиливать тихий вход",
        load("InputBoost") != "0",
        free,
    );
    item(m, 30, "Смягчать отражения", load("Dry") != "0", true);
    let inputs = CreatePopupMenu();
    let id = load("Device");
    item(inputs, 100, "Автоматически", id.is_empty(), true);
    let mut channels = 1;
    for (i, d) in ds.iter().take(899).enumerate() {
        item(inputs, 101 + i, &d.name, id == d.id, true);
        if id.is_empty() || id == d.id {
            channels = channels.max(d.channels);
        }
    }
    sub(m, inputs, "Микрофон", free);
    let ch = CreatePopupMenu();
    for i in 0..channels.min(128) {
        item(
            ch,
            1000 + i,
            &format!("Вход {}", i + 1),
            i as i32 == number("Channel", 127),
            true,
        );
    }
    sub(m, ch, "Канал", free);
    AppendMenuW(m, MF_SEPARATOR, 0, null());
    item(
        m,
        31,
        if number("Paused", 1) > 0 {
            "Включить обработку"
        } else {
            "Выключить обработку"
        },
        false,
        free,
    );
    if !free {
        item(
            m,
            40,
            if wav::paused() {
                "Продолжить запись"
            } else {
                "Приостановить запись"
            },
            false,
            true,
        );
    }
    item(
        m,
        if free { 32 } else { 39 },
        if free {
            if HOTKEY.load(Relaxed) {
                "Записать WAV\tCtrl+Alt+R"
            } else {
                "Записать WAV"
            }
        } else {
            if HOTKEY.load(Relaxed) {
                "Остановить и сохранить WAV\tCtrl+Alt+R"
            } else {
                "Остановить и сохранить WAV"
            }
        },
        false,
        !free || RUNNING.load(Acquire),
    );
    item(m, 33, "Папка для записей…", false, free);
    item(m, 34, "Открыть папку", false, true);
    item(
        m,
        35,
        "Запускать при входе",
        !read(RUN, NAME).is_empty(),
        true,
    );
    item(m, 36, "Настройки звука", false, true);
    item(m, 37, "Выход", false, true);
    m
}
pub unsafe fn test_menu(_: HWND) -> bool {
    let m = build(&audio::inputs());
    let ok = GetMenuItemCount(m) >= 18 && GetMenuState(m, 37, MF_BYCOMMAND) != u32::MAX;
    DestroyMenu(m);
    ok
}
fn folder() -> PathBuf {
    let f = load("Folder");
    if !f.is_empty() {
        return f.into();
    }
    let mut buf = [0u16; 260];
    unsafe {
        if SHGetFolderPathW(
            null_mut(),
            CSIDL_MYMUSIC as i32,
            null_mut(),
            0,
            buf.as_mut_ptr(),
        ) >= 0
        {
            return PathBuf::from(String::from_utf16_lossy(
                &buf[..buf.iter().position(|&v| v == 0).unwrap_or(260)],
            ))
            .join(NAME);
        }
    }
    PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default())
        .join("Music")
        .join(NAME)
}
unsafe fn alert(h: HWND, s: &str) {
    MessageBoxW(h, wide(s).as_ptr(), wide(NAME).as_ptr(), MB_ICONWARNING);
}
unsafe fn menu(h: HWND) {
    let ds = audio::inputs();
    let m = build(&ds);
    let mut area = RECT::default();
    SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut area as *mut RECT).cast(), 0);
    SetForegroundWindow(h);
    let id = TrackPopupMenu(
        m,
        TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_RIGHTALIGN | TPM_BOTTOMALIGN,
        area.right - 10,
        area.bottom - 10,
        0,
        h,
        null(),
    );
    DestroyMenu(m);
    PostMessageW(h, WM_NULL, 0, 0);
    match id {
        10..=13 => {
            save("Mode", id - 10);
            configure();
        }
        20..=22 => save("Model", id - 20),
        30 => {
            save("Dry", if load("Dry") == "0" { 1 } else { 0 });
            configure();
        }
        31 => save("Paused", 1 - number("Paused", 1)),
        40 => wav::toggle_pause(),
        39 => wav::stop(),
        32 if !RUNNING.load(Acquire) || wav::recording() => (),
        32 => start_wav(h),
        33 => {
            let b = BROWSEINFOW {
                hwndOwner: h,
                ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
                ..Default::default()
            };
            let p = SHBrowseForFolderW(&b);
            if !p.is_null() {
                let mut buf = [0u16; 260];
                if SHGetPathFromIDListW(p, buf.as_mut_ptr()) != 0 {
                    save(
                        "Folder",
                        String::from_utf16_lossy(
                            &buf[..buf.iter().position(|&x| x == 0).unwrap_or(260)],
                        ),
                    );
                }
                windows_sys::Win32::System::Com::CoTaskMemFree(p.cast());
            }
        }
        34 | 36 => {
            let target = if id == 34 {
                let dir = folder();
                let _ = std::fs::create_dir_all(&dir);
                dir.to_string_lossy().to_string()
            } else {
                "ms-settings:sound".to_string()
            };
            ShellExecuteW(h, null(), wide(&target).as_ptr(), null(), null(), SW_SHOW);
        }
        35 => {
            if !read(RUN, NAME).is_empty() {
                RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide(NAME).as_ptr());
            } else {
                startup(true);
            }
        }
        37 => PostQuitMessage(0),
        38 => save("InputBoost", if load("InputBoost") == "0" { 1 } else { 0 }),
        100..=999 => {
            save(
                "Device",
                ds.get((id - 101) as usize).map_or("", |d| d.id.as_str()),
            );
            save("Channel", 0);
        }
        1000..=1127 => save("Channel", id - 1000),
        _ => (),
    }
    if matches!(id,20..=22|31|38|100..=1127) {
        GEN.fetch_add(1, Release);
    }
}
unsafe fn start_wav(h: HWND) {
    let dir = folder();
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    if std::fs::create_dir_all(&dir)
        .and_then(|_| wav::start(&dir.join(format!("C1-{time}.wav"))))
        .is_err()
    {
        alert(h, "Не удалось открыть файл WAV");
    }
}
pub unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    if m == WM_HOTKEY && w == 1 {
        if wav::recording() {
            wav::stop();
        } else if RUNNING.load(Acquire) {
            start_wav(h);
        } else {
            alert(h, "Включите обработку и проверьте микрофон.");
        }
        notify(h, NIM_MODIFY);
        return 0;
    }
    if m == WM_APP + 2 || (m == WM_APP + 1 && matches!(l as u32, WM_LBUTTONUP | WM_RBUTTONUP)) {
        menu(h);
        return 0;
    }
    if m == WM_APP + 3 {
        SELECT.store(30, Release);
        return 0;
    }
    if m == WM_TIMER {
        if SELECT.load(Acquire) > 0 {
            if audio::select_default() {
                SELECT.store(0, Release);
            } else if SELECT.fetch_sub(1, AcqRel) == 1 {
                alert(
                    h,
                    "Проверьте выбор микрофона C1 Studio в настройках звука Windows.",
                );
            }
        }
        notify(h, NIM_MODIFY);
        if wav::FAULT.swap(false, Relaxed) {
            alert(h, "Ошибка записи WAV. Проверьте свободное место.");
        }
        return 0;
    }
    if m == WM_ENDSESSION && w != 0 {
        QUIT.store(true, Release);
        wav::stop();
        return 0;
    }
    if m == WM_DESTROY {
        PostQuitMessage(0);
        return 0;
    }
    if m >= 0xc000 && m == RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) {
        notify(h, NIM_ADD);
    }
    DefWindowProcW(h, m, w, l)
}
