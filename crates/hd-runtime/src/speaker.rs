//! Plays the sound through the speakers.
//!
//! The system asks for sound in a thread of its own, whenever it needs some.
//! The game makes sound once per picture. A short queue between them evens
//! that out; neither side ever waits for the other to fill or empty it.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{BufferSize, ErrorKind, Stream, StreamConfig};
use hd_runtime::{SAMPLE_RATE, SoundOutput};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

/// Samples in the queue when it begins to play, about 60 ms: some pictures
/// take longer than others, on phones even more. This is also how late the
/// sound is.
const START : usize = SAMPLE_RATE as usize * if cfg!(target_os = "android") { 130 } else { 60 } / 1000;

/// The queue may grow to this many samples, about 150 ms, or 300 on phones.
const FULL : usize = SAMPLE_RATE as usize * if cfg!(target_os = "android") { 300 } else { 150 } / 1000;
/// The same while the game runs faster, when it is always longer.
const FAST_FULL : usize = 3 * FULL;
/// While the game runs faster, so much of its sound is played as it is, about
/// 120 ms, and then the rest of the queue is skipped.
const PIECE : usize = SAMPLE_RATE as usize * 120 / 1000;
/// The end of one piece and the start of the next are mixed for about 20 ms, so
/// that there is no crack between them.
const MIXED : usize = SAMPLE_RATE as usize * 20 / 1000;

/// The window changes this while the sound plays.
#[derive(Default)]
pub struct Control {
    /// In percent.
    pub volume : AtomicU8,
    /// The game runs faster than the console, so there is more sound than time.
    pub fast : AtomicBool,
}

/// The square, since the ear hears half of the levels as more than half as
/// loud.
fn quieter(levels : &mut [i16], volume : u8) {
    let factor = (volume as i32).pow(2);
    levels.iter_mut().for_each(|level| *level = (*level as i32 * factor / 10_000) as i16);
}

#[derive(Default)]
struct Queue {
    samples : VecDeque<[i16; 2]>,
    playing : bool,
    is_fast : bool,
    /// How much of a piece was played.
    played : usize,
    /// How the last piece would go on.
    end : VecDeque<[i16; 2]>,
}

impl Queue {
    /// Adds sound of the game. The oldest is dropped when there is too much,
    /// down to the usual length: one gap is better than one every few ms.
    fn push(&mut self, samples : &[[i16; 2]]) {
        self.samples.extend(samples);
        if self.samples.len() > if self.is_fast { FAST_FULL } else { FULL } {
            self.samples.drain(..self.samples.len() - START);
        }
    }

    /// Writes the next levels, left and right in turn, or silence. After the
    /// queue ran empty it has to reach `START` again, for the same reason.
    fn take(&mut self, levels : &mut [i16], is_fast : bool) {
        self.playing |= self.samples.len() >= START;
        self.is_fast = is_fast;
        for pair in levels.chunks_exact_mut(2) {
            if is_fast && self.played >= PIECE {
                self.skip();
            }
            let sample = if self.playing { self.next() } else { None };
            self.playing = sample.is_some();
            pair.copy_from_slice(&sample.unwrap_or_default());
        }
    }
}

impl Queue {
    /// Leaves out what is too much. Nobody knows how fast the PC can run the game,
    /// but the queue shows it. Playing it faster instead would change the pitch,
    /// and with every change of the speed again: like a scratched record.
    fn skip(&mut self) {
        let more = self.samples.len().saturating_sub(START);
        if more >= MIXED {
            self.end = self.samples.drain(..more).take(MIXED).collect();
            self.played = 0;
        }
    }

    /// The next sample, at the start of a piece mixed with the end of the last one.
    fn next(&mut self) -> Option<[i16; 2]> {
        let sample = self.samples.pop_front()?;
        self.played = self.played.saturating_add(1);
        let old = self.end.len() as i32;
        let Some(end) = self.end.pop_front() else { return Some(sample) };
        Some([0, 1].map(|n| ((end[n] as i32 * old + sample[n] as i32 * (MIXED as i32 - old)) / MIXED as i32) as i16))
    }
}

/// Opens the speakers that the system uses. The sound stops when the `Stream`
/// is dropped.
pub fn open(control : Arc<Control>) -> Result<(SoundOutput, Stream), cpal::Error> {
    let device = cpal::default_host().default_output_device().ok_or(ErrorKind::DeviceNotAvailable)?;
    // Windows converts this to the rate of the device
    let config = StreamConfig { channels : 2, sample_rate : SAMPLE_RATE, buffer_size : BufferSize::Default };
    let queue = Arc::new(Mutex::new(Queue::default()));
    let filled = queue.clone();
    let stream = device.build_output_stream(
        config,
        move |levels : &mut [i16], _ : &_| {
            queue.lock().unwrap().take(levels, control.fast.load(Relaxed));
            quieter(levels, control.volume.load(Relaxed));
        },
        |error| match error.kind() {
            // The sound goes on after these
            ErrorKind::DeviceChanged | ErrorKind::Xrun | ErrorKind::RealtimeDenied => {}
            _ => eprintln!("ses kesildi: {error}"),
        },
        None,
    )?;
    stream.play()?;
    Ok((Box::new(move |samples| filled.lock().unwrap().push(samples)), stream))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Samples that are told apart by their number.
    fn samples(numbers : std::ops::Range<usize>) -> Vec<[i16; 2]> {
        numbers.map(|n| [n as i16, -(n as i16)]).collect()
    }

    fn take(queue : &mut Queue, count : usize) -> Vec<[i16; 2]> {
        let mut levels = vec![99; count * 2];
        queue.take(&mut levels, false);
        levels.chunks_exact(2).map(|pair| [pair[0], pair[1]]).collect()
    }

    /// Nothing is heard before the queue is long enough, then everything in
    /// order, and after running empty it has to fill up again.
    #[test]
    fn waits_until_there_is_enough() {
        let mut queue = Queue::default();
        queue.push(&samples(1..START));
        assert_eq!(take(&mut queue, 10), [[0, 0]; 10]);
        queue.push(&samples(START..START + 1));
        assert_eq!(take(&mut queue, 100), samples(1..101));
        let rest = take(&mut queue, START);
        assert_eq!(rest[..START - 100], samples(101..START + 1));
        assert_eq!(rest[START - 100..], [[0, 0]; 100]);
        queue.push(&samples(1..START));
        assert_eq!(take(&mut queue, 10), [[0, 0]; 10]);
    }

    /// Three times the sound in the same time: it keeps its pitch, there is no gap
    /// and no crack, and as the game slows down again it is played as it is.
    #[test]
    fn faster() {
        // A tone, whose steps show both the pitch and a crack
        let tone = |n : usize| ((n as f32 * 0.05).sin() * 10_000.0) as i16;
        let mut queue = Queue::default();
        let (mut played, mut levels) = (Vec::new(), [0; 2 * 300]);
        for n in 0..400 {
            queue.push(&(n * 900..(n + 1) * 900).map(|n| [tone(n); 2]).collect::<Vec<_>>());
            assert!(queue.samples.len() <= FAST_FULL);
            queue.take(&mut levels, true);
            played.extend(levels.chunks_exact(2).map(|pair| pair[0]));
        }
        let played = &played[3000..];
        assert!(played.windows(2).all(|pair| (pair[0] as i32 - pair[1] as i32).abs() < 1500));
        let waves = played.windows(2).filter(|pair| pair[0] < 0 && pair[1] >= 0).count() as f32;
        let wanted = played.len() as f32 * 0.05 / std::f32::consts::TAU;
        assert!((0.93..1.07).contains(&(waves / wanted)), "{waves} {wanted}");
        assert!(played.windows(50).all(|part| part.iter().any(|level| *level != 0)));
        queue.samples = samples(1..START + 1).into();
        queue.end.clear();
        assert_eq!(take(&mut queue, 10), samples(1..11));
    }

    /// All the way up changes nothing, all the way down is silent.
    #[test]
    fn volume() {
        let at = |volume| {
            let mut levels = [i16::MIN, -100, 0, i16::MAX];
            quieter(&mut levels, volume);
            levels
        };
        assert_eq!([at(100), at(50), at(0)], [[i16::MIN, -100, 0, i16::MAX], [-8192, -25, 0, 8191], [0; 4]]);
    }

    /// Nobody takes the sound: the queue stays short and keeps the newest.
    #[test]
    fn drops_the_oldest() {
        let mut queue = Queue::default();
        queue.push(&samples(0..FULL));
        assert_eq!(queue.samples.len(), FULL);
        queue.push(&samples(FULL..FULL + 1));
        assert_eq!(Vec::from(queue.samples), samples(FULL + 1 - START..FULL + 1));
    }
}
