//! Measures how long the graphics card needs for something.

use std::cell::Cell;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::time::Duration;
use wgpu::*;

/// For one render pass that is drawn again and again.
pub struct Clock {
    /// None if the graphics card cannot measure.
    parts : Option<Parts>,
    /// The last result has not come back yet. Meanwhile nothing is measured.
    is_busy : Arc<AtomicBool>,
    /// The pass that is being written down is measured.
    runs : Cell<bool>,
    /// In nanoseconds, 0 before the first result.
    time : Arc<AtomicU64>,
}

struct Parts {
    /// When the pass began and ended.
    times : QuerySet,
    written : Buffer,
    /// What the processor can read.
    copy : Buffer,
    /// Nanoseconds in each unit of `times`.
    unit : f32,
}

const SIZE : u64 = 16;

impl Clock {
    pub fn new(device : &Device, queue : &Queue) -> Clock {
        let parts = device.features().contains(Features::TIMESTAMP_QUERY).then(|| {
            let buffer = |usage| device.create_buffer(&BufferDescriptor { label : None, size : SIZE, usage, mapped_at_creation : false });
            Parts {
                times : device.create_query_set(&QuerySetDescriptor { label : None, ty : QueryType::Timestamp, count : 2 }),
                written : buffer(BufferUsages::QUERY_RESOLVE | BufferUsages::COPY_SRC),
                copy : buffer(BufferUsages::MAP_READ | BufferUsages::COPY_DST),
                unit : queue.get_timestamp_period(),
            }
        });
        Clock { parts, is_busy : Arc::default(), runs : Cell::new(false), time : Arc::default() }
    }

    /// For the pass that is measured.
    pub fn writes(&self) -> Option<RenderPassTimestampWrites<'_>> {
        let parts = self.parts.as_ref().filter(|_| !self.is_busy.load(Relaxed))?;
        self.runs.set(true);
        Some(RenderPassTimestampWrites { query_set : &parts.times, beginning_of_pass_write_index : Some(0), end_of_pass_write_index : Some(1) })
    }

    /// After the pass, before its commands are submitted.
    pub fn stop(&self, encoder : &mut CommandEncoder) {
        if let Some(parts) = self.parts.as_ref().filter(|_| self.runs.get()) {
            encoder.resolve_query_set(&parts.times, 0..2, &parts.written, 0);
            encoder.copy_buffer_to_buffer(&parts.written, 0, &parts.copy, 0, SIZE);
        }
    }

    /// After the commands were submitted. The result comes with a later `poll`.
    pub fn read(&self) {
        let Some(parts) = self.parts.as_ref().filter(|_| self.runs.replace(false)) else { return };
        self.is_busy.store(true, Relaxed);
        let (copy, unit, is_busy, time) = (parts.copy.clone(), parts.unit, self.is_busy.clone(), self.time.clone());
        parts.copy.map_async(MapMode::Read, .., move |result| {
            if result.is_ok() {
                if let Ok(bytes) = copy.get_mapped_range(..) {
                    let [start, end] = [0, 8].map(|at| u64::from_le_bytes(std::array::from_fn(|n| bytes[at + n])));
                    time.store((end.saturating_sub(start) as f64 * unit as f64) as u64, Relaxed);
                }
                copy.unmap();
            }
            is_busy.store(false, Relaxed);
        });
    }

    /// Of the last pass that is known. None if nothing is.
    pub fn time(&self) -> Option<Duration> {
        Some(self.time.load(Relaxed)).filter(|time| *time > 0).map(Duration::from_nanos)
    }
}
