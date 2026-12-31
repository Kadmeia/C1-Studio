#![allow(unexpected_cfgs)]
#[macro_use]
extern crate objc;
use cocoa_foundation::foundation::{NSPoint, NSRect, NSSize};
use objc::{
    declare::ClassDecl,
    runtime::{Class, Object, Sel, BOOL, NO, YES},
};
use std::{
    cell::RefCell,
    ffi::{c_void, CStr, CString},
    path::PathBuf,
    ptr::null_mut,
};
mod audio;
mod wav;
use audio::{Device, Session};
type Id = *mut Object;
const NIL: Id = std::ptr::null_mut();
#[link(name = "AppKit", kind = "framework")]
#[link(name = "AVFoundation", kind = "framework")]
#[link(name = "ServiceManagement", kind = "framework")]
extern "C" {
    static AVMediaTypeAudio: Id;
}
#[repr(C)]
struct EventType(u32, u32);
#[link(name = "Carbon", kind = "framework")]
extern "C" {
    fn GetApplicationEventTarget() -> Id;
    fn CreateEvent(
        allocator: Id,
        class: u32,
        kind: u32,
        time: f64,
        flags: u32,
        out: &mut Id,
    ) -> i32;
    fn SendEventToEventTarget(e: Id, t: Id) -> i32;
    fn ReleaseEvent(e: Id);
    fn InstallEventHandler(
        t: Id,
        cb: extern "C" fn(Id, Id, Id) -> i32,
        n: u32,
        k: &EventType,
        ctx: Id,
        r: *mut Id,
    ) -> i32;
    fn RegisterEventHotKey(
        key: u32,
        flags: u32,
        id: EventType,
        t: Id,
        options: u32,
        h: &mut Id,
    ) -> i32;
}
unsafe fn hotkey() -> bool {
    let t = GetApplicationEventTarget();
    let mut h = NIL;
    let event = EventType(u32::from_be_bytes(*b"keyb"), 6);
    // Physical R key with Command and Option. Carbon delivers the event on the main run loop.
    InstallEventHandler(t, hot, 1, &event, NIL, null_mut()) == 0
        && RegisterEventHotKey(
            15,
            0x900,
            EventType(u32::from_be_bytes(*b"C1ST"), 1),
            t,
            0,
            &mut h,
        ) == 0
}
extern "C" fn hot(_: Id, _: Id, _: Id) -> i32 {
    dispatch(9);
    0
}
macro_rules! send {($($t:tt)*)=>{{let _:()=msg_send![$($t)*];}}}
unsafe fn ns(s: &str) -> Id {
    let c = CString::new(s.replace('\0', "")).unwrap();
    msg_send![class!(NSString),stringWithUTF8String:c.as_ptr()]
}
unsafe fn text(v: Id) -> String {
    if v == NIL {
        return String::new();
    }
    let p: *const i8 = msg_send![v, UTF8String];
    if p.is_null() {
        return String::new();
    }
    CStr::from_ptr(p).to_string_lossy().into_owned()
}
unsafe fn prefs() -> Id {
    msg_send![class!(NSUserDefaults), standardUserDefaults]
}
unsafe fn get(k: &str) -> String {
    text(msg_send![prefs(),stringForKey:ns(k)])
}
unsafe fn num(k: &str) -> isize {
    msg_send![prefs(),integerForKey:ns(k)]
}
unsafe fn set(k: &str, v: isize) {
    send![prefs(),setInteger:v forKey:ns(k)]
}
unsafe fn save(k: &str, s: &str) {
    send![prefs(),setObject:ns(s) forKey:ns(k)]
}
unsafe fn folder() -> PathBuf {
    let u: Id = msg_send![prefs(),URLForKey:ns("wavDirectory")];
    if u != NIL {
        return PathBuf::from(text(msg_send![u, path]));
    }
    PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join("Music/C1 Studio")
}
unsafe fn url(s: &str) -> Id {
    msg_send![class!(NSURL),URLWithString:ns(s)]
}
unsafe fn alert(s: &str) {
    let a: Id = msg_send![class!(NSAlert), new];
    send![a,setMessageText:ns(s)];
    let _: isize = msg_send![a, runModal];
    send![a, release]
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}
unsafe fn color(c: u32) -> Id {
    msg_send![class!(NSColor),colorWithSRGBRed:((c>>16)as f64/255.) green:(((c>>8)&255)as f64/255.) blue:((c&255)as f64/255.) alpha:1f64]
}
unsafe fn bg(v: Id, c: u32, r: f64) {
    send![v,setWantsLayer:YES];
    let l: Id = msg_send![v, layer];
    let cg: *const c_void = msg_send![color(c), CGColor];
    send![l,setBackgroundColor:cg];
    send![l,setCornerRadius:r]
}
unsafe fn view(root: Id, f: NSRect, c: u32, r: f64) -> Id {
    let v: Id = msg_send![class!(NSView), alloc];
    let v: Id = msg_send![v,initWithFrame:f];
    bg(v, c, r);
    send![root,addSubview:v];
    send![v, release];
    v
}
unsafe fn label(root: Id, f: NSRect, s: &str, size: f64, weight: f64, c: u32) -> Id {
    let v: Id = msg_send![class!(NSTextField),labelWithString:ns(s)];
    send![v,setFrame:f];
    let font: Id = msg_send![class!(NSFont),systemFontOfSize:size weight:weight];
    send![v,setFont:font];
    send![v,setTextColor:color(c)];
    send![v,setLineBreakMode:4isize];
    send![root,addSubview:v];
    v
}
unsafe fn button(root: Id, target: Id, tag: isize, f: NSRect) -> Id {
    let v: Id =
        msg_send![class!(NSButton),buttonWithTitle:ns("") target:target action:sel!(command:)];
    send![v,setFrame:f];
    send![v,setBordered:NO];
    send![v,setTag:tag];
    send![root,addSubview:v];
    v
}
unsafe fn symbol(name: &str, tip: &str) -> Id {
    msg_send![class!(NSImage),imageWithSystemSymbolName:ns(name) accessibilityDescription:ns(tip)]
}
unsafe fn style(v: Id, icon: &str, title: &str, tip: &str, c: u32, fg: u32, r: f64) {
    bg(v, c, r);
    let image = symbol(icon, tip);
    let cfg: Id = msg_send![class!(NSImageSymbolConfiguration),configurationWithPointSize:16f64 weight:0.4f64];
    let img: Id = msg_send![image,imageWithSymbolConfiguration:cfg];
    send![v,setImage:img];
    send![v,setImagePosition:if title.is_empty(){1isize}else{0isize}];
    send![v,setTitle:ns(if icon=="record.circle"{"◉  Запись"}else{title.trim()})];
    send![v,setToolTip:ns(tip)];
    send![v,setAccessibilityLabel:ns(tip)];
    send![v,setContentTintColor:color(fg)];
    let font: Id = msg_send![class!(NSFont),systemFontOfSize:15f64 weight:0.4f64];
    send![v,setFont:font];
}
const LIME: u32 = 0xc8ff38;
const WHITE: u32 = 0xfafafa;
const DARK: u32 = 0x131516;
const ORANGE: u32 = 0xffb442;
const RED: u32 = 0xff7267;
struct Ui {
    target: Id,
    status: Id,
    pop: Id,
    root: Id,
    dot: Id,
    info: Id,
    more: Id,
    primary: Id,
    stop: Id,
    bars: Vec<Id>,
    last: i32,
    key: bool,
}
impl Ui {
    unsafe fn new(target: Id, key: bool) -> Self {
        let bar: Id = msg_send![class!(NSStatusBar), systemStatusBar];
        let item: Id = msg_send![bar,statusItemWithLength:-1f64];
        let _: Id = msg_send![item, retain];
        let status: Id = msg_send![item, button];
        send![status,setTarget:target];
        send![status,setAction:sel!(command:)];
        send![status,setTag:0isize];
        let pop: Id = msg_send![class!(NSPopover), new];
        send![pop,setBehavior:1isize];
        let vc: Id = msg_send![class!(NSViewController), new];
        let root: Id = msg_send![class!(NSView), alloc];
        let root: Id = msg_send![root,initWithFrame:rect(0.,0.,332.,196.)];
        bg(root, DARK, 0.);
        send![vc,setView:root];
        send![pop,setContentViewController:vc];
        send![pop,setContentSize:NSSize::new(332.,196.)];
        send![vc, release];
        send![root, release];
        let dot = view(root, rect(17., 160., 10., 10.), LIME, 5.);
        label(
            root,
            rect(35., 154., 105., 20.),
            "C1 STUDIO",
            14.,
            0.62,
            WHITE,
        );
        let info = label(root, rect(138., 154., 125., 20.), "", 12., 0.3, WHITE);
        send![info,setAlignment:2isize];
        let more = button(root, target, 3, rect(274., 150., 42., 30.));
        style(more, "ellipsis", "", "Настройки", 0x363839, WHITE, 15.);
        let bars = (0..60)
            .map(|i| view(root, rect(17. + 5. * i as f64, 102., 3., 4.), LIME, 1.5))
            .collect();
        let primary = button(root, target, 1, rect(16., 16., 300., 44.));
        let stop = button(root, target, 2, rect(171., 16., 145., 44.));
        style(
            stop,
            "stop.fill",
            "",
            "Остановить и сохранить WAV",
            RED,
            DARK,
            22.,
        );
        Self {
            target,
            status,
            pop,
            root,
            dot,
            info,
            more,
            primary,
            stop,
            bars,
            last: -1,
            key,
        }
    }
    unsafe fn show(&self) {
        let shown: BOOL = msg_send![self.pop, isShown];
        if shown == YES {
            send![self.pop, close];
            return;
        }
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        send![app,activateIgnoringOtherApps:YES];
        send![self.pop,showRelativeToRect:rect(0.,0.,24.,22.) ofView:self.status preferredEdge:1usize];
    }
    unsafe fn draw(&mut self, state: i32, info: &str, peak: f32) {
        let c = match state {
            1 => RED,
            2 | 3 | 5 | 6 => ORANGE,
            4 => 0x999999,
            _ => LIME,
        };
        if state != self.last {
            self.last = state;
            bg(self.dot, c, 5.);
            let (icon, title, tip) = match state {
                1 => ("pause.fill", "", "Приостановить запись"),
                2 => ("play.fill", "", "Продолжить запись"),
                3 => ("mic.badge.xmark", "  Проверить вход", "Выбрать микрофон"),
                4 => ("power", "  Включить обработку", "Включить обработку"),
                5 => ("lock.open", "  Доступ к микрофону", "Открыть настройки"),
                _ => (
                    "record.circle",
                    "  Запись",
                    if self.key {
                        "Начать запись WAV  ⌥⌘R"
                    } else {
                        "Начать запись WAV"
                    },
                ),
            };
            let rec = matches!(state, 1 | 2);
            send![self.stop,setHidden:if rec{NO}else{YES}];
            send![self.primary,setFrame:rect(16.,16.,if rec{145.}else{300.},44.)];
            style(
                self.primary,
                icon,
                title,
                tip,
                if state == 1 { 0x383a3b } else { LIME },
                if state == 1 { WHITE } else { DARK },
                22.,
            );
            let img = symbol(
                match state {
                    1 => "record.circle.fill",
                    2 => "pause.circle.fill",
                    3 | 5 => "mic.badge.xmark",
                    4 => "power",
                    _ => "waveform.circle.fill",
                },
                "C1 Studio",
            );
            send![self.status,setImage:img];
            send![self.status,setContentTintColor:color(c)];
        }
        send![self.info,setStringValue:ns(info)];
        send![self.info,setTextColor:color(c)];
        send![self.status,setToolTip:ns(&format!("C1 Studio · {info}"))];
        let z = self.bars.remove(0);
        self.bars.push(z);
        let h = 3. + 58. * ((peak.max(0.0001).log10() + 3.) / 3.).clamp(0., 1.).powi(2) as f64;
        bg(
            z,
            if peak > 0.93 {
                ORANGE
            } else if h > 3. {
                LIME
            } else {
                0x535655
            },
            1.5,
        );
        send![z,setFrame:rect(312.,104.-h/2.,3.,h)];
        for (i, &v) in self.bars.iter().enumerate() {
            let f: NSRect = msg_send![v, frame];
            send![v,setFrameOrigin:NSPoint::new(17.+5.*i as f64,f.origin.y)]
        }
    }
}
unsafe fn menu() -> Id {
    let m: Id = msg_send![class!(NSMenu), new];
    send![m,setAutoenablesItems:NO];
    msg_send![m, autorelease]
}
unsafe fn sep(m: Id) {
    let i: Id = msg_send![class!(NSMenuItem), separatorItem];
    send![m,addItem:i]
}
unsafe fn item(m: Id, t: Id, id: isize, title: &str, checked: bool, enabled: bool) -> Id {
    let i: Id = msg_send![m,addItemWithTitle:ns(title) action:sel!(command:) keyEquivalent:ns("")];
    send![i,setTag:id];
    send![i,setTarget:t];
    send![i,setState:checked as isize];
    send![i,setEnabled:if enabled{YES}else{NO}];
    i
}
unsafe fn sub(m: Id, t: Id, title: &str, enabled: bool) -> Id {
    let i = item(m, t, -1, title, false, enabled);
    let s = menu();
    send![i,setSubmenu:s];
    s
}
const PROFILES: [&str; 4] = ["Естественный", "Диктор", "Подкаст", "Стрим"];
unsafe fn login() -> Id {
    msg_send![class!(SMAppService), mainAppService]
}
unsafe fn registered() -> bool {
    let v: isize = msg_send![login(), status];
    v == 1
}
unsafe fn autostart() {
    let mut e: Id = NIL;
    let ok: BOOL = if registered() {
        msg_send![login(),unregisterAndReturnError:&mut e]
    } else {
        msg_send![login(),registerAndReturnError:&mut e]
    };
    let v: isize = msg_send![login(), status];
    if ok == NO || v == 2 {
        send![class!(SMAppService), openSystemSettingsLoginItems]
    }
}
struct Studio {
    ui: Ui,
    devices: Vec<Device>,
    session: Option<Session>,
    prior: u32,
    routed: bool,
    ready: bool,
    tick: u32,
    progress: (u32, u32),
    stall: u32,
    asking: bool,
    denied: bool,
    message: String,
    clip: u32,
    quiet: u32,
}
impl Studio {
    unsafe fn settings(&self) {
        let m = menu();
        let t = self.ui.target;
        let free = !self.recording();
        item(m, t, 4, "Обработка микрофона", num("paused") == 0, free);
        let p = sub(m, t, "Голос", true);
        for (i, name) in PROFILES.iter().enumerate() {
            item(
                p,
                t,
                10 + i as isize,
                name,
                num("profile3") == i as isize,
                true,
            );
        }
        sep(p);
        item(p, t, 14, "Смягчать отражения", get("dry3") != "0", true);
        if self.ready && voice::room::voice_room(3) == 1 {
            let hum = voice::room::voice_room(1);
            item(
                p,
                t,
                -1,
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
        let model = sub(m, t, "Шумоподавление", free);
        for (i, name) in ["Автоматически", "DPDFNet8 HR", "RNNoise"]
            .iter()
            .enumerate()
        {
            item(
                model,
                t,
                20 + i as isize,
                name,
                num("model3") == i as isize,
                true,
            );
        }
        if self.ready {
            sep(model);
            item(
                model,
                t,
                -1,
                if voice::voice_deep_status() == 1 {
                    "Работает DPDFNet8 HR"
                } else {
                    "Работает RNNoise"
                },
                false,
                false,
            );
        }
        let d = sub(m, t, "Микрофон", free);
        let chosen = get("chosenMic");
        item(d, t, 30, "Автоматически", chosen.is_empty(), true);
        for (i, v) in self.devices.iter().enumerate() {
            item(d, t, 1000 + i as isize, &v.name, v.uid == chosen, true);
        }
        if let Some(s) = &self.session {
            if s.mic.count > 1 {
                let ch = sub(m, t, "Канал микрофона", free);
                for j in 1..=s.mic.count {
                    item(
                        ch,
                        t,
                        2000 + j as isize,
                        &format!("Вход {j}"),
                        channel(&s.mic) == j,
                        true,
                    );
                }
            }
            item(
                m,
                t,
                -1,
                &format!("{} · Вход {} · 48 кГц", s.mic.name, channel(&s.mic)),
                false,
                false,
            );
        }
        item(m, t, -1, &self.message, false, false);
        sep(m);
        item(m, t, 5, "Папка для записей…", false, free);
        item(m, t, 6, "Открыть папку в Finder", false, true);
        item(
            m,
            t,
            -1,
            if self.ui.key {
                "Запись / Стоп    ⌥⌘R"
            } else {
                "⌥⌘R недоступно"
            },
            false,
            false,
        );
        sep(m);
        item(m, t, 7, "Запускать при входе", registered(), true);
        item(m, t, 8, "Завершить C1 Studio", false, true);
        if arg("--ui-test") {
            let count: isize = msg_send![m, numberOfItems];
            assert!(count >= 10);
            return;
        }
        let _: BOOL = msg_send![m,popUpMenuPositioningItem:NIL atLocation:NSPoint::new(0.,0.) inView:self.ui.more];
    }
    fn recording(&self) -> bool {
        self.session.as_ref().is_some_and(Session::recording)
    }
    unsafe fn stop(&mut self) {
        if let Some(s) = &mut self.session {
            if !s.stop() {
                alert("Не удалось сохранить WAV полностью. Проверьте свободное место.")
            }
        }
    }
    unsafe fn close(&mut self) {
        self.stop();
        if let Some(s) = self.session.take() {
            if let Some(b) = &s.sink {
                if audio::current() == b.id && b.id != self.prior {
                    audio::set_input(self.prior);
                }
            }
        }
        self.ready = false;
        self.routed = false;
        self.stall = 0;
        self.tick = 0;
        self.progress = (0, 0);
        self.quiet = 0;
        self.clip = 0;
    }
    unsafe fn record(&mut self) {
        if self.recording() {
            self.stop();
            return;
        }
        if !self.ready {
            alert("Включите обработку и проверьте доступ к микрофону.");
            return;
        }
        let dir = if arg("--ui-test") {
            test_path()
        } else {
            folder()
        };
        let date: Id = msg_send![class!(NSDate), date];
        let fmt: Id = msg_send![class!(NSDateFormatter), new];
        send![fmt,setDateFormat:ns("yyyy-MM-dd HH.mm.ss.SSS")];
        let name = text(msg_send![fmt,stringFromDate:date]);
        send![fmt, release];
        let path = dir.join(format!("C1 {name}.wav"));
        if std::fs::create_dir_all(&dir)
            .and_then(|_| self.session.as_mut().unwrap().record(&path))
            .is_err()
        {
            alert("Не удалось начать запись. Проверьте папку для записей.")
        }
    }
    unsafe fn action(&mut self, id: isize) {
        if self.recording() && matches!(id,4|5|20..=22|30|1000..=2128) {
            return;
        }
        match id {
            0 => self.ui.show(),
            1 if self.recording() => self.session.as_ref().unwrap().pause(),
            1 if num("paused") != 0 => {
                set("paused", 0);
                self.tick = 0
            }
            1 if self.denied => {
                let ws: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
                let _: BOOL = msg_send![ws,openURL:url("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone")];
            }
            1 if !self.ready => self.settings(),
            1 | 9 => self.record(),
            2 => self.stop(),
            3 => self.settings(),
            4 => {
                self.close();
                set("paused", (num("paused") == 0) as isize)
            }
            5 => {
                let p: Id = msg_send![class!(NSOpenPanel), openPanel];
                send![p,setCanChooseDirectories:YES];
                send![p,setCanChooseFiles:NO];
                send![p,setCanCreateDirectories:YES];
                let result: isize = msg_send![p, runModal];
                if result == 1 {
                    let u: Id = msg_send![p, URL];
                    send![prefs(),setURL:u forKey:ns("wavDirectory")]
                }
            }
            6 => {
                let dir = folder();
                if std::fs::create_dir_all(&dir).is_ok() {
                    let ws: Id = msg_send![class!(NSWorkspace), sharedWorkspace];
                    let u: Id = msg_send![class!(NSURL),fileURLWithPath:ns(&dir.to_string_lossy())];
                    let _: BOOL = msg_send![ws,openURL:u];
                } else {
                    alert("Папка недоступна")
                }
            }
            7 => autostart(),
            8 => {
                self.close();
                let app: Id = msg_send![class!(NSApplication), sharedApplication];
                send![app,terminate:NIL]
            }
            10..=13 => {
                set("profile3", id - 10);
                voice::voice_profile((id - 10) as i32)
            }
            14 => {
                set("dry3", (get("dry3") == "0") as isize);
                voice::room::voice_dry_room(num("dry3") as i32)
            }
            20..=22 => {
                self.close();
                set("model3", id - 20);
                voice::voice_model((id - 20) as i32)
            }
            30 | 1000..=1511 => {
                self.close();
                save(
                    "chosenMic",
                    if id == 30 {
                        ""
                    } else {
                        &self.devices[id as usize - 1000].uid
                    },
                )
            }
            2001..=2128 => {
                if let Some(s) = &self.session {
                    set(&format!("channel.{}", s.mic.uid), id - 2000)
                }
                self.close()
            }
            _ => (),
        }
    }
    unsafe fn scan(&mut self) {
        let (list, sink) = audio::devices();
        self.devices = list;
        if num("paused") != 0 {
            self.message = "Обработка выключена".into();
            return;
        }
        if sink.as_ref().is_some_and(|b| audio::output() == b.id) {
            self.close();
            self.message = "Выберите наушники для вывода".into();
            return;
        }
        let chosen = get("chosenMic");
        let prior = get("previousAudioInput");
        let current = audio::current();
        if let Some(s) = &self.session {
            if self.devices.contains(&s.mic) && s.sink == sink {
                return;
            }
            self.close();
            return;
        }
        let mic = self
            .devices
            .iter()
            .filter(|v| {
                if !chosen.is_empty() {
                    v.uid == chosen
                } else {
                    v.preferred
                        || v.id == current
                        || v.uid == prior
                        || (self.devices.len() == 1 && prior.is_empty())
                }
            })
            .max_by_key(|v| (v.id == current, v.uid == prior, v.preferred))
            .cloned();
        let Some(mic) = mic else {
            self.message = "Нет микрофона".into();
            return;
        };
        let auth: isize =
            msg_send![class!(AVCaptureDevice),authorizationStatusForMediaType:AVMediaTypeAudio];
        self.denied = auth == 1 || auth == 2;
        if auth != 3 {
            self.message = "Нужен доступ к микрофону".into();
            if auth == 0 && !self.asking {
                self.asking = true;
                let done = block::ConcreteBlock::new(|_: BOOL| {}).copy();
                send![class!(AVCaptureDevice),requestAccessForMediaType:AVMediaTypeAudio completionHandler:&*done];
            }
            return;
        }
        let ch = channel(&mic);
        self.prior = self
            .devices
            .iter()
            .find(|d| d.uid == prior)
            .map_or(mic.id, |d| d.id);
        match Session::start(mic, ch - 1, sink) {
            Ok(s) => {
                self.session = Some(s);
                self.message = "Подключение".into()
            }
            Err(e) => self.message = format!("Ошибка Core Audio {e}"),
        }
    }
    unsafe fn update(&mut self) {
        if self.tick % 25 == 0 {
            self.scan()
        }
        self.tick = self.tick.wrapping_add(1);
        let mut peak = 0.;
        if let Some(s) = &mut self.session {
            let progress = s.progress();
            if self.progress.0 == progress.0 || (s.running && self.progress.1 == progress.1) {
                self.stall += 1
            } else {
                self.stall = 0
            }
            self.progress = progress;
            if self.stall > 35 || s.ready().is_err() {
                self.close();
                self.message = "Повторное подключение".into();
                return;
            }
            peak = s.peak();
            if peak > 0.93 {
                self.clip = 36
            } else {
                self.clip = self.clip.saturating_sub(1)
            }
            if peak < 0.0005 {
                self.quiet = self.quiet.saturating_add(1)
            } else {
                self.quiet = 0
            }
            if progress.0 > 0 && (s.sink.is_none() || progress.1 > 0) {
                self.ready = true;
                if let Some(b) = &s.sink {
                    if !self.routed {
                        let old = audio::current();
                        if old != b.id {
                            if let Some(d) = self.devices.iter().find(|d| d.id == old) {
                                self.prior = old;
                                save("previousAudioInput", &d.uid)
                            }
                            audio::set_input(b.id);
                        }
                        self.routed = true;
                    }
                    if self.tick % 25 == 1 || self.message == "Подключение" {
                        self.message = if audio::current() == b.id {
                            b.name.clone()
                        } else {
                            format!("Выберите {}", b.name)
                        }
                    }
                } else {
                    self.message = "Локально · после установки перезагрузите Mac".into()
                }
            }
            if s.failed() && s.recording() {
                self.stop()
            }
        }
        let mut state = if num("paused") != 0 {
            4
        } else if self.denied {
            5
        } else if !self.ready {
            3
        } else if self
            .session
            .as_ref()
            .and_then(|s| s.sink.as_ref())
            .is_none_or(|b| self.message != b.name)
        {
            6
        } else {
            0
        };
        let mut info = match state {
            4 => "Выключено",
            5 => "Нет доступа",
            3 => {
                if self.session.is_some() {
                    "Подключение"
                } else {
                    "Нет входа"
                }
            }
            6 => "Локально",
            _ => PROFILES[num("profile3").clamp(0, 3) as usize],
        }
        .to_string();
        if self.ready {
            if self.clip > 0 {
                info = "Убавьте гейн".into()
            } else if self.quiet > 100 {
                info = "Нет сигнала".into()
            } else if voice::voice_deep_status() < 0 {
                info = "RNNoise".into()
            }
        }
        if let Some(s) = &self.session {
            if s.recording() {
                state = if s.paused() { 2 } else { 1 };
                let n = s.seconds();
                info = format!(
                    "{} {:02}:{:02}",
                    if state == 2 { "Ⅱ" } else { "●" },
                    n / 60,
                    n % 60
                )
            }
        }
        self.ui.draw(state, &info, peak)
    }
}
unsafe fn channel(d: &Device) -> u32 {
    let v = num(&format!("channel.{}", d.uid));
    let n = if v == 0 {
        num(&format!("channel.{}", d.name))
    } else {
        v
    };
    n.clamp(1, d.count as isize) as u32
}
thread_local! {
 static STUDIO:RefCell<Option<Studio>>=const{RefCell::new(None)};
 static PENDING:std::cell::Cell<Option<isize>>=const{std::cell::Cell::new(None)};
}
fn dispatch(id: isize) {
    STUDIO.with(|state| unsafe {
        if let Ok(mut app) = state.try_borrow_mut() {
            if let Some(s) = app.as_mut() {
                if id == -3 {
                    s.close();
                    return;
                }
                if id >= 0 {
                    s.action(id)
                }
                while let Some(n) = PENDING.with(|p| p.take()) {
                    s.action(n)
                }
                s.update();
            }
        } else if id >= 0 && id != 9 {
            PENDING.with(|p| p.set(Some(id)))
        }
    })
}
extern "C" fn command(_: &Object, _: Sel, v: Id) {
    dispatch(unsafe { msg_send![v, tag] })
}
extern "C" fn tick(_: &Object, _: Sel, _: Id) {
    dispatch(-2)
}
extern "C" fn quit(_: &Object, _: Sel, _: Id) {
    dispatch(-3)
}
extern "C" fn reopen(_: &Object, _: Sel, _: Id, _: BOOL) -> BOOL {
    dispatch(0);
    YES
}
unsafe fn delegate() -> Id {
    let mut d = ClassDecl::new("C1Controller", class!(NSObject)).unwrap();
    for (sel, cb) in [
        (sel!(command:), command as extern "C" fn(&Object, Sel, Id)),
        (sel!(tick:), tick),
        (sel!(applicationWillTerminate:), quit),
    ] {
        d.add_method(sel, cb)
    }
    d.add_method(
        sel!(applicationShouldHandleReopen:hasVisibleWindows:),
        reopen as extern "C" fn(&Object, Sel, Id, BOOL) -> BOOL,
    );
    let cls: &Class = d.register();
    msg_send![cls, new]
}
unsafe fn preview(ui: &mut Ui) {
    let w: Id = msg_send![class!(NSWindow), alloc];
    let bounds = rect(0., 0., 332., 196.);
    let w: Id = msg_send![w,initWithContentRect:bounds styleMask:0usize backing:2usize defer:NO];
    send![w,setContentView:ui.root];
    for (state, name, info) in [
        (0, "panel", "Диктор"),
        (1, "recording", "● 01:23"),
        (2, "paused", "Ⅱ 01:23"),
    ] {
        for i in 0..60 {
            let f = i as f32;
            ui.draw(
                state,
                info,
                0.008 + 0.38 * (f * 0.24).sin().abs().powi(3) * (f * 0.072).cos().abs(),
            );
        }
        send![ui.root, layoutSubtreeIfNeeded];
        let b: Id = msg_send![ui.root,bitmapImageRepForCachingDisplayInRect:bounds];
        send![ui.root,cacheDisplayInRect:bounds toBitmapImageRep:b];
        let dict: Id = msg_send![class!(NSDictionary), dictionary];
        let bytes: Id = msg_send![b,representationUsingType:4usize properties:dict];
        let ok: BOOL = msg_send![bytes,writeToFile:ns(&format!("{name}.png")) atomically:YES];
        assert_eq!(ok, YES)
    }
}
fn arg(flag: &str) -> bool {
    std::env::args().any(|a| a == flag)
}
fn test_path() -> PathBuf {
    std::env::temp_dir().join(format!("C1-ui-{}", std::process::id()))
}
// Carbon sends one release per physical shortcut, even when the key is held.
unsafe fn test_shortcut() {
    let mut e = NIL;
    assert_eq!(
        CreateEvent(NIL, u32::from_be_bytes(*b"keyb"), 6, 0., 0, &mut e),
        0
    );
    let rc = SendEventToEventTarget(e, GetApplicationEventTarget());
    ReleaseEvent(e);
    assert_eq!(rc, 0);
}
unsafe fn test_controls() {
    std::fs::create_dir(test_path()).unwrap();
    let (primary, stop) = STUDIO.with(|state| {
        let mut v = state.borrow_mut();
        let s = v.as_mut().unwrap();
        s.tick = 1;
        s.ready = true;
        s.session = Some(Session::mock());
        s.settings();
        (s.ui.primary, s.ui.stop)
    });
    let verify = |rec: bool, paused: bool| {
        STUDIO.with(|state| {
            let v = state.borrow();
            let s = v.as_ref().unwrap();
            assert_eq!(s.recording(), rec);
            assert_eq!(s.session.as_ref().unwrap().paused(), paused);
        })
    };
    for button in [true, false] {
        test_shortcut();
        verify(true, false);
        dispatch(3);
        send![primary,performClick:NIL];
        verify(true, true);
        send![primary,performClick:NIL];
        verify(true, false);
        dispatch(3);
        send![primary,performClick:NIL];
        verify(true, true);
        if button {
            send![stop,performClick:NIL];
        } else {
            test_shortcut();
        }
        verify(false, false);
    }
    let dir = test_path();
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().collect();
    assert_eq!(files.len(), 2);
    for file in files {
        let path = file.unwrap().path();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), 44);
        std::fs::remove_file(path).unwrap();
    }
    std::fs::remove_dir(dir).unwrap();
    println!(
        "PASS: Carbon hotkey event, pause/resume buttons, stop by button and shortcut, 2 WAV files"
    );
}
fn main() {
    unsafe {
        let _pool: Id = msg_send![class!(NSAutoreleasePool), new];
        // LaunchAgent handles only the first login. Later logins follow SMAppService preferences.
        if arg("--first-login") && num("opened") != 0 {
            return;
        }
        if arg("--test") {
            voice::voice_model(if arg("--deep") { 1 } else { 2 });
            audio::test();
            if arg("--deep") {
                assert_eq!(voice::voice_deep_status(), 1)
            }
            return;
        }
        if arg("--devices") {
            println!("{:?}", audio::devices());
            return;
        }
        let app: Id = msg_send![class!(NSApplication), sharedApplication];
        let _: BOOL = msg_send![app,setActivationPolicy:1isize];
        let target = delegate();
        send![app,setDelegate:target];
        let mut ui = Ui::new(target, !arg("--preview") && hotkey());
        if arg("--ui-test") {
            println!("Carbon hotkey registered: {}", ui.key);
            assert!(ui.key);
        }
        if arg("--preview") {
            preview(&mut ui);
            return;
        }
        voice::voice_profile(num("profile3") as i32);
        voice::voice_model(num("model3") as i32);
        voice::room::voice_dry_room((get("dry3") != "0") as i32);
        let s = Studio {
            ui,
            session: None,
            devices: vec![],
            prior: 0,
            routed: false,
            ready: false,
            tick: 0,
            stall: 0,
            progress: (0, 0),
            denied: false,
            asking: false,
            message: String::new(),
            clip: 0,
            quiet: 0,
        };
        STUDIO.with(|x| *x.borrow_mut() = Some(s));
        if arg("--ui-test") {
            test_controls();
            dispatch(-3);
            return;
        }
        let _: Id = msg_send![class!(NSTimer),scheduledTimerWithTimeInterval:0.06f64 target:target selector:sel!(tick:) userInfo:NIL repeats:YES];
        if num("autoInitialized") == 0
            && std::env::current_exe().is_ok_and(|p| p.starts_with("/Applications"))
        {
            set("autoInitialized", 1);
            if !registered() {
                autostart()
            }
        }
        if num("opened") == 0 {
            set("opened", 1);
            dispatch(0)
        }
        send![app, run];
        dispatch(-3);
    }
}
