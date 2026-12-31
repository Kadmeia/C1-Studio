// Classify the WASAPI friendly name without treating C1's own capture pin
// as a physical microphone, including when it is selected by default.
fn classify(name: &str) -> i32 {
    let upper = name.to_uppercase();
    if upper.ends_with("(C1 AUDIO LAB)") || upper.ends_with("- C1 AUDIO LAB)") {
        return 4;
    }
    if upper == "C1 STUDIO" || upper.ends_with("(C1 STUDIO)") || upper.ends_with("- C1 STUDIO)") {
        return 2;
    }
    // Ignore virtual cables to prevent feedback when Windows uses one by default.
    if upper.contains("VIRTUAL CABLE")
        || upper.starts_with("CABLE OUTPUT")
        || upper.starts_with("CABLE INPUT")
    {
        return 1;
    }
    0
}
#[no_mangle]
pub unsafe extern "C" fn voice_endpoint(text: *const u16, len: usize) -> i32 {
    if text.is_null() || len == 0 {
        return 0;
    }
    classify(&String::from_utf16_lossy(std::slice::from_raw_parts(
        text, len,
    )))
}
#[test]
fn routes() {
    assert_eq!(classify("Микрофон (C1 Audio Lab)"), 4);
    assert_eq!(classify("Микрофон (C1 Studio)"), 2);
    assert_eq!(classify("Speakers (2- C1 Studio)"), 2);
    assert_eq!(classify("CABLE Output (Virtual Cable)"), 1);
    assert_eq!(classify("Лин. вход (3- BEHRINGER USB WDM AUDIO 2.8.40)"), 0);
}
