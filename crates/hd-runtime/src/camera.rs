//! Keeps the camera of the 3D scenes still.

use crate::{Cpu, Memory};
use hd_rom::Title;

/// The game is about to place the camera. R1 is 1 for every other picture: the
/// camera then stands about half a pixel further to the right and up, and the
/// game mixes each picture with the one before. On the DS that makes edges
/// smoother. The graphics card smooths them itself, in pictures so large that
/// both positions would be seen, as double edges. So it gets a camera that
/// does not move; the processor draws like the DS.
///
/// Last Window has the number of the picture in R0 there, and moves the camera
/// for the odd ones.
#[unsafe(no_mangle)]
unsafe extern "C" fn camera_placed(cpu : *mut Cpu, mem : *const Memory) {
    let (cpu, mem) = unsafe { (&mut *cpu, &*mem) };
    if mem.video.studio.has_painter() {
        cpu.r[odd(mem.title)] = 0;
    }
}

/// The register that is odd when the camera shall be moved.
fn odd(title : Title) -> usize {
    match title {
        Title::HotelDusk => 1,
        Title::LastWindow => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gpu;

    /// Only the graphics card gets a still camera. Nothing to compare on a PC
    /// without one.
    #[test]
    fn still_for_the_graphics_card() {
        let (mut cpu, mut mem) = (Cpu::default(), Memory::default());
        (cpu.r[0], cpu.r[1]) = (5, 1);
        unsafe { camera_placed(&mut cpu, &mem) };
        assert_eq!((cpu.r[0], cpu.r[1]), (5, 1));
        // Borrowed from the other tests, which wait as long
        let mut painter = gpu::tests::painter();
        let has_card = painter.is_some();
        mem.video.studio.set_painter(painter.take());
        unsafe { camera_placed(&mut cpu, &mem) };
        let hotel_dusk = (cpu.r[0], cpu.r[1]);
        mem.title = Title::LastWindow;
        unsafe { camera_placed(&mut cpu, &mem) };
        *painter = mem.video.studio.take_painter();
        assert_eq!([hotel_dusk, (cpu.r[0], cpu.r[1])], if has_card { [(5, 0), (0, 0)] } else { [(5, 1); 2] });
    }
}
