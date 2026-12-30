//! The desktop's short notice sound.

#[cfg(windows)]
pub fn play() {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBeep(kind: u32) -> i32;
    }
    // MB_ICONASTERISK. SAFETY: takes a plain constant and has no preconditions.
    unsafe { MessageBeep(0x40) };
}

#[cfg(not(windows))]
pub fn play() {
    use std::sync::atomic::{AtomicBool, Ordering};
    static PLAYING: AtomicBool = AtomicBool::new(false);
    // Holding an arrow key must not stack up sounds.
    if PLAYING.swap(true, Ordering::AcqRel) {
        return;
    }
    std::thread::spawn(|| {
        #[cfg(target_os = "macos")]
        let players: [(&str, &[&str]); 1] = [("afplay", &["/System/Library/Sounds/Tink.aiff"])];
        #[cfg(not(target_os = "macos"))]
        let players: [(&str, &[&str]); 3] = [
            ("canberra-gtk-play", &["-i", "bell"]),
            ("pw-play", &["/usr/share/sounds/freedesktop/stereo/bell.oga"]),
            ("paplay", &["/usr/share/sounds/freedesktop/stereo/bell.oga"]),
        ];
        for (program, args) in players {
            let status = std::process::Command::new(program).args(args).status();
            if status.is_ok_and(|status| status.success()) {
                break;
            }
        }
        PLAYING.store(false, Ordering::Release);
    });
}
