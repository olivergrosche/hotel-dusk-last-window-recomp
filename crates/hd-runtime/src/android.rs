//! Where Android starts the game. Java hands over what the player does, see
//! crates/hd-android/java. Sources: docs.rs/android-activity; developer.android.com,
//! "JNI tips", "Native libraries".

use crate::pad::source;
use crate::window;
use std::ffi::{CString, c_int, c_void};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use winit::event::TouchPhase;
use winit::platform::android::activity::AndroidApp;

static APP : OnceLock<AndroidApp> = OnceLock::new();

/// What the window needs to know about the app.
pub fn app() -> AndroidApp {
    APP.get().expect("android_main comes first").clone()
}

/// This thread is more important than others: like THREAD_PRIORITY_URGENT_DISPLAY
/// of android.os.Process.
pub fn hurry() {
    // Without the permission everything stays as it was
    // SAFETY: only numbers
    unsafe { libc::setpriority(libc::PRIO_PROCESS, 0, -8) };
}

/// Threads that make the pictures of the game.
static WORKERS : Mutex<Vec<i32>> = Mutex::new(Vec::new());

/// For a thread that helps the game.
pub fn help_game() {
    hurry();
    // SAFETY: a plain system call
    WORKERS.lock().unwrap().push(unsafe { libc::gettid() });
}

/// Tells the system how long the game worked for a picture, so that it makes the
/// cores fast enough. Otherwise it sees threads that often wait, and saves
/// power. Android has this since version 13; without it nothing happens.
/// https://developer.android.com/ndk/reference/group/a-performance-hint
pub fn worked(time : Duration, wanted : Duration) {
    type Pointer = *mut c_void;
    struct Hints {
        manager : unsafe extern "C" fn() -> Pointer,
        create : unsafe extern "C" fn(Pointer, *const i32, usize, i64) -> Pointer,
        report : unsafe extern "C" fn(Pointer, i64) -> c_int,
        close : unsafe extern "C" fn(Pointer),
    }
    struct Session {
        pointer : Pointer,
        threads : Vec<i32>,
    }
    // SAFETY: only used while the lock is held
    unsafe impl Send for Session {}
    static HINTS : OnceLock<Option<Hints>> = OnceLock::new();
    static SESSION : Mutex<Session> = Mutex::new(Session { pointer : std::ptr::null_mut(), threads : Vec::new() });
    // SAFETY: the functions have these types in performance_hint.h
    let hints = HINTS.get_or_init(|| unsafe {
        let library = libc::dlopen(c"libandroid.so".as_ptr(), libc::RTLD_NOW);
        let find = |name : &std::ffi::CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|found| !library.is_null() && !found.is_null());
        Some(Hints {
            manager : std::mem::transmute::<Pointer, unsafe extern "C" fn() -> Pointer>(find(c"APerformanceHint_getManager")?),
            create : std::mem::transmute::<Pointer, unsafe extern "C" fn(Pointer, *const i32, usize, i64) -> Pointer>(find(c"APerformanceHint_createSession")?),
            report : std::mem::transmute::<Pointer, unsafe extern "C" fn(Pointer, i64) -> c_int>(find(c"APerformanceHint_reportActualWorkDuration")?),
            close : std::mem::transmute::<Pointer, unsafe extern "C" fn(Pointer)>(find(c"APerformanceHint_closeSession")?),
        })
    });
    let Some(hints) = hints else { return };
    // SAFETY: as above; the session is closed only once
    unsafe {
        let mut session = SESSION.lock().unwrap();
        let mut workers = WORKERS.lock().unwrap();
        // Any of the threads of the game may finish a picture
        let this = libc::gettid();
        if !workers.contains(&this) {
            workers.push(this);
        }
        if session.threads != *workers {
            // One that is gone would make all of them invalid
            workers.retain(|thread| libc::access(CString::new(format!("/proc/self/task/{thread}")).unwrap().as_ptr(), libc::F_OK) == 0);
            if !session.pointer.is_null() {
                (hints.close)(session.pointer);
            }
            let manager = (hints.manager)();
            session.pointer = if manager.is_null() { manager } else { (hints.create)(manager, workers.as_ptr(), workers.len(), wanted.as_nanos() as i64) };
            session.threads.clone_from(&workers);
            eprintln!("performance hints for {} threads: {}", workers.len(), !session.pointer.is_null());
        }
        if !session.pointer.is_null() {
            (hints.report)(session.pointer, (time.as_nanos() as i64).max(1));
        }
    }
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

/// Waits until the gamepad shall rumble, and says how strong, from 1 to 255.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Game_kick(_ : *mut c_void, _ : *mut c_void) -> i32 {
    (source::wait_for_kick() * 255.0).clamp(1.0, 255.0) as i32
}

/// Waits until the first page needs something from Java.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Start_wish(_ : *mut c_void, _ : *mut c_void) -> i32 {
    crate::player::wish()
}

/// The first page is in front again, or a file was copied.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Start_look(_ : *mut c_void, _ : *mut c_void) {
    window::look();
}

/// The buttons of the gamepad, as bits in the order of `source::Button`, and its
/// sticks. For Java down is positive.
#[unsafe(no_mangle)]
extern "system" fn Java_hoteldusk_Game_pad(_ : *mut c_void, _ : *mut c_void, held : i32, x : f32, y : f32, right_x : f32, right_y : f32) {
    source::change((held as u32, [[x, -y], [right_x, -right_y]]));
}
