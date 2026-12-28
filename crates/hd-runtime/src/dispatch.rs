//! Finds and calls translated functions by their address in the game.

use crate::overlays::Overlays;
use crate::{Cpu, Memory, interpret};
use hd_rom::Title;
use std::collections::BTreeSet;
use std::sync::{Mutex, OnceLock};

/// Signature shared by all generated functions.
pub type GeneratedFn = unsafe extern "C" fn(*mut Cpu, *mut Memory);

/// One translated function. Must match `Function` in `include/hd_runtime.h`.
#[repr(C)]
pub struct Function {
    /// -1 for code that is always loaded.
    overlay : i32,
    /// Odd for Thumb functions, like the target of `BX`.
    address : u32,
    run : GeneratedFn,
}

static LIBRARY : OnceLock<&[Function]> = OnceLock::new();

/// Takes these functions, sorted by address, instead of the built-in ones.
pub fn use_library(functions : &'static [Function]) {
    // A second library would have the same functions
    let _ = LIBRARY.set(functions);
}

/// Every translated function, sorted by address.
fn functions(title : Title) -> &'static [Function] {
    LIBRARY.get().copied().unwrap_or_else(|| built_in(title))
}

/// Whether the code of this game is a part of the program.
pub fn is_built_in(title : Title) -> bool {
    !built_in(title).is_empty()
}

/// What `hd-recomp --translate` produced before this program was built.
fn built_in(title : Title) -> &'static [Function] {
    /// The table with this name, and how long it is.
    #[allow(unused_macros)]
    macro_rules! table {
        ($functions:ident, $count:ident) => {{
            // C only passes the Memory pointer back to Rust, so its layout is irrelevant
            #[allow(improper_ctypes)]
            unsafe extern "C" {
                static $functions : Function;
                static $count : u32;
            }
            // SAFETY: the generated code defines the table as a constant array with
            // so many elements.
            unsafe { std::slice::from_raw_parts(&raw const $functions, $count as usize) }
        }};
    }
    match title {
        #[cfg(has_generated)]
        Title::HotelDusk => table!(hd_functions, hd_function_count),
        #[cfg(has_generated_lw)]
        Title::LastWindow => table!(lw_functions, lw_function_count),
        #[allow(unreachable_patterns)]
        _ => &[],
    }
}

/// Overlays share addresses, so `loaded` decides which function is meant.
fn find(functions : &[Function], loaded : &Overlays, addr : u32) -> Result<GeneratedFn, String> {
    let first = functions.partition_point(|f| f.address < addr);
    let mut matches = functions[first..]
        .iter()
        .take_while(|f| f.address == addr)
        .filter(|f| f.overlay < 0 || loaded.contains_key(&(f.overlay as u32)));
    match (matches.next(), matches.next()) {
        (Some(only), None) => Ok(only.run),
        (Some(_), Some(_)) => Err(format!("{addr:#010x}: bu fonksiyon yüklü birden çok overlay'de var")),
        (None, _) => Err(format!("{addr:#010x}: bu adreste çevrilmiş fonksiyon yok (yüklü overlay'ler: {:?})", loaded.keys())),
    }
}

/// The translated function at `addr`, if there is one.
pub fn native(mem : &Memory, addr : u32) -> Option<GeneratedFn> {
    // For tests: everything runs from the memory, except what exchanges stacks
    static ALL : OnceLock<bool> = OnceLock::new();
    let swaps = match mem.title {
        Title::HotelDusk => [0x020C_42E0, 0x020C_432C],
        Title::LastWindow => [0x0207_13CC, 0x0207_1418],
    };
    if *ALL.get_or_init(|| std::env::var_os("HD_INTERPRET").is_some()) && !swaps.contains(&addr) {
        return None;
    }
    find(functions(mem.title), &mem.overlays, addr).ok()
}

/// Says which functions are not translated, each one once.
fn report_untranslated(addr : u32) {
    static SEEN : Mutex<BTreeSet<u32>> = Mutex::new(BTreeSet::new());
    if SEEN.lock().unwrap().insert(addr) {
        eprintln!("{addr:#010x}: çevrilmedi, komut komut çalışıyor");
    }
}

/// Where functions return to when the runtime calls them.
const RETURN_ADDRESS : u32 = 0xFFFF_FFF0;

/// Calls the game function at `addr` the way `BL` would. Panics if it is not
/// translated or does not return to the caller.
pub fn call(addr : u32, cpu : &mut Cpu, mem : &mut Memory) {
    // SAFETY: both pointers come from live, exclusive references, and the
    // generated code only uses them during the call.
    unsafe { call_raw(addr, cpu, mem) };
}

/// Like `call`, for code that itself runs inside a call.
///
/// # Safety
/// The pointers must be those `call` passed on, and the caller must not hold
/// references made from them: other threads of the game may run meanwhile.
pub unsafe fn call_raw(addr : u32, cpu : *mut Cpu, mem : *mut Memory) {
    unsafe {
        (*cpu).r[14] = RETURN_ADDRESS;
        call_indirect(cpu, mem, addr);
        assert_eq!((*cpu).r[15], RETURN_ADDRESS, "{addr:#010x} yanlış adrese döndü");
    }
}

// Entry points for the generated C code, declared in include/hd_runtime.h. A
// panic in them prints its message and aborts the program.

/// Runs the function at `addr`; LR is already set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn call_indirect(cpu : *mut Cpu, mem : *mut Memory, addr : u32) {
    #[cfg(test)]
    if let Some((_, run)) = crate::threads::tests::GAME.iter().find(|(at, _)| *at == addr) {
        return unsafe { run(cpu, mem) };
    }
    // SAFETY: `mem` is the pointer `call` passed in; the borrow ends before
    // the function runs.
    match native(unsafe { &*mem }, addr) {
        Some(run) => unsafe { run(cpu, mem) },
        None => {
            report_untranslated(addr);
            unsafe { interpret::run(cpu, mem, addr) }
        }
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn bad_return(cpu : *mut Cpu, mem : *mut Memory, expected : u32) {
    // The video decoder of Last Window is written by hand and jumps between its
    // parts with addresses in LR that no compiler would make
    unsafe { interpret::run_until(cpu, mem, (*cpu).r[15], expected) }
}

#[unsafe(no_mangle)]
extern "C" fn bad_jump(addr : u32) {
    panic!("{addr:#010x} adresindeki jump table'da böyle bir sıra yok");
}

#[unsafe(no_mangle)]
extern "C" fn untranslated(addr : u32) {
    panic!("{addr:#010x}: bu fonksiyon çevrilmedi, eksikleri `hd-recomp --scan` listeler");
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `find` relies on the order of the generated table.
    #[test]
    fn generated_table_is_sorted() {
        for title in hd_rom::TITLES {
            assert!(functions(title).windows(2).all(|f| (f[0].address, f[0].overlay) < (f[1].address, f[1].overlay)));
        }
    }

    unsafe extern "C" fn first(_ : *mut Cpu, _ : *mut Memory) {}
    unsafe extern "C" fn second(cpu : *mut Cpu, _ : *mut Memory) {
        unsafe { (*cpu).r[0] = 2 };
    }

    /// The loaded overlay decides between functions at the same address;
    /// anything that is not exactly one function is an error.
    #[test]
    fn find_respects_loaded_overlays() {
        let table = [
            Function { overlay : -1, address : 0x1000, run : first },
            Function { overlay : 1, address : 0x2000, run : first },
            Function { overlay : 2, address : 0x2000, run : second },
        ];
        let result = |loaded : &[u32], addr| {
            let mut cpu = Cpu::default();
            let run = find(&table, &loaded.iter().map(|&id| (id, 0..0)).collect(), addr).ok()?;
            unsafe { run(&mut cpu, std::ptr::null_mut()) };
            Some(cpu.r[0])
        };
        assert_eq!(result(&[], 0x1000), Some(0));
        assert_eq!(result(&[1], 0x2000), Some(0));
        assert_eq!(result(&[0, 2], 0x2000), Some(2));
        assert_eq!(result(&[], 0x2000), None);
        assert_eq!(result(&[1, 2], 0x2000), None);
        assert_eq!(result(&[1], 0x1004), None);
        assert_eq!(result(&[1], 0x1001), None);
    }
}
