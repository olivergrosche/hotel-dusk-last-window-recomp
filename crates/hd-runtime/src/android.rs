//! Where Android starts the game. Java hands over what the player does, see
//! crates/hd-android/java. Sources: docs.rs/android-activity; developer.android.com,
//! "JNI tips", "Native libraries".

use crate::pad::source;
use crate::window;
use std::ffi::c_void;
use std::sync::OnceLock;
use winit::event::TouchPhase;
use winit::platform::android::activity::AndroidApp;

static APP : OnceLock<AndroidApp> = OnceLock::new();

/// What the window needs to know about the app.
pub fn app() -> AndroidApp {
    APP.get().expect("android_main comes first").clone()
}

unsafe extern "C" {
    /// man 2 setpriority. On Linux `which` 0 and `who` 0 mean this thread.
    fn setpriority(which : i32, who : u32, priority : i32) -> i32;
}

/// This thread is more important than others: like THREAD_PRIORITY_URGENT_DISPLAY
/// of android.os.Process.
pub fn hurry() {
    // Without the permission everything stays as it was
    // SAFETY: only numbers
    unsafe { setpriority(0, 0, -8) };
}

/// Runs in a thread of its own. The app ends when it returns.
#[unsafe(no_mangle)]
fn android_main(app : AndroidApp) {
    let _ = APP.set(app);
    hurry();
    // Before the game runs nothing else tells the player why the app ends
    std::panic::set_hook(Box::new(|panic| {
        eprintln!("{panic}");
        crate::player::show(&panic.to_string());
    }));
    crate::main();
    // Something of the game may still run in other threads
    std::process::exit(0);
}

/// A finger on the screen, in pixels: it comes, moves or goes.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Game_touch(_ : *mut c_void, _ : *mut c_void, id : i32, phase : i32, x : f32, y : f32) {
    let phase = match phase {
        0 => TouchPhase::Started,
        1 => TouchPhase::Moved,
        _ => TouchPhase::Ended,
    };
    window::touch(id as u64, phase, (x, y));
}

/// The button "back" of the device.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Game_back(_ : *mut c_void, _ : *mut c_void) {
    window::back();
}

/// The buttons of the gamepad, as bits in the order of `source::Button`, and its
/// sticks. For Java down is positive.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Game_pad(_ : *mut c_void, _ : *mut c_void, held : i32, x : f32, y : f32, right_x : f32, right_y : f32) {
    source::change((held as u32, [[x, -y], [right_x, -right_y]]));
}
