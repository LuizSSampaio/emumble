//! Lock-free, zero-allocation single-producer single-consumer (SPSC) PCM ring buffers.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::traits::AudioError;

/// Producer handle for pushing PCM samples into a bounded SPSC ring without allocating.
#[derive(Debug)]
pub struct AudioSpscProducer {
    producer: Producer<f32>,
    overrun_count: Arc<AtomicU64>,
    underrun_count: Arc<AtomicU64>,
    dropped_samples: Arc<AtomicU64>,
    capacity: usize,
}

/// Consumer handle for popping PCM samples from a bounded SPSC ring without allocating.
#[derive(Debug)]
pub struct AudioSpscConsumer {
    consumer: Consumer<f32>,
    overrun_count: Arc<AtomicU64>,
    underrun_count: Arc<AtomicU64>,
    dropped_samples: Arc<AtomicU64>,
    capacity: usize,
}

/// Creates a bounded lock-free SPSC PCM ring buffer with the requested sample capacity.
pub fn spsc_ring(capacity: usize) -> Result<(AudioSpscProducer, AudioSpscConsumer), AudioError> {
    if capacity == 0 {
        return Err(AudioError::InvalidParameter(
            "SPSC ring buffer capacity must be > 0".to_owned(),
        ));
    }
    let (producer, consumer) = RingBuffer::new(capacity);
    let overrun_count = Arc::new(AtomicU64::new(0));
    let underrun_count = Arc::new(AtomicU64::new(0));
    let dropped_samples = Arc::new(AtomicU64::new(0));
    Ok((
        AudioSpscProducer {
            producer,
            overrun_count: Arc::clone(&overrun_count),
            underrun_count: Arc::clone(&underrun_count),
            dropped_samples: Arc::clone(&dropped_samples),
            capacity,
        },
        AudioSpscConsumer {
            consumer,
            overrun_count,
            underrun_count,
            dropped_samples,
            capacity,
        },
    ))
}

impl AudioSpscProducer {
    /// Pushes as many samples as currently fit without blocking or allocating.
    ///
    /// If the ring cannot fit the entire slice, the excess samples are dropped and
    /// `overrun_count` is incremented once for the overrun event. Returns the number
    /// of samples actually written.
    pub fn push_samples_zero_alloc(&mut self, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let (written, remainder) = self.producer.push_partial_slice(samples);
        if !remainder.is_empty() {
            self.overrun_count.fetch_add(1, Ordering::Relaxed);
            self.dropped_samples
                .fetch_add(remainder.len() as u64, Ordering::Relaxed);
        }
        written.len()
    }

    /// Returns the number of free sample slots currently available to write.
    pub fn available_write(&self) -> usize {
        self.producer.slots()
    }

    /// Returns the total ring capacity in samples.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the cumulative number of overrun events observed on this ring.
    pub fn overrun_count(&self) -> u64 {
        self.overrun_count.load(Ordering::Relaxed)
    }

    /// Returns the cumulative number of underrun events observed on this ring.
    pub fn underrun_count(&self) -> u64 {
        self.underrun_count.load(Ordering::Relaxed)
    }

    /// Returns the cumulative number of individual samples dropped due to overruns.
    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples.load(Ordering::Relaxed)
    }

    /// Returns `true` if the consumer half has been dropped.
    pub fn is_abandoned(&self) -> bool {
        self.producer.is_abandoned()
    }
}

impl AudioSpscConsumer {
    /// Pops exactly `out.len()` samples into `out` when enough samples are buffered.
    ///
    /// Returns `true` when `out` was completely filled, or `false` (leaving `out`
    /// untouched and preserving buffered partial alignment) while incrementing
    /// `underrun_count`.
    pub fn pop_exact(&mut self, out: &mut [f32]) -> bool {
        if out.is_empty() {
            return true;
        }
        if self.consumer.slots() < out.len() {
            self.underrun_count.fetch_add(1, Ordering::Relaxed);
            return false;
        }
        self.consumer.pop_entire_slice(out).is_ok()
    }

    /// Pops up to `out.len()` available samples and zero-fills any remaining tail.
    ///
    /// Increments `underrun_count` whenever fewer than `out.len()` samples were ready.
    /// Returns the number of real samples popped from the ring.
    pub fn pop_or_zero(&mut self, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let (popped, remainder) = self.consumer.pop_partial_slice(out);
        let popped_len = popped.len();
        if !remainder.is_empty() {
            remainder.fill(0.0);
            self.underrun_count.fetch_add(1, Ordering::Relaxed);
        }
        popped_len
    }

    /// Pops as many samples as are currently available up to `out.len()` without zero-filling.
    pub fn pop_partial(&mut self, out: &mut [f32]) -> usize {
        if out.is_empty() {
            return 0;
        }
        let (popped, _) = self.consumer.pop_partial_slice(out);
        popped.len()
    }

    /// Discards up to `max_samples` queued samples without allocating.
    pub fn discard(&mut self, max_samples: usize) -> usize {
        let to_drop = self.consumer.slots().min(max_samples);
        if to_drop == 0 {
            return 0;
        }
        if let Ok(chunk) = self.consumer.read_chunk(to_drop) {
            chunk.commit_all();
            to_drop
        } else {
            0
        }
    }

    /// Drains all currently queued samples without allocating.
    pub fn clear(&mut self) -> usize {
        let available = self.consumer.slots();
        self.discard(available)
    }

    /// Returns the number of buffered samples currently available to read.
    pub fn available_samples(&self) -> usize {
        self.consumer.slots()
    }

    /// Returns the total ring capacity in samples.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Returns the cumulative number of underrun events observed on this ring.
    pub fn underrun_count(&self) -> u64 {
        self.underrun_count.load(Ordering::Relaxed)
    }

    /// Returns the cumulative number of overrun events observed on this ring.
    pub fn overrun_count(&self) -> u64 {
        self.overrun_count.load(Ordering::Relaxed)
    }

    /// Returns the cumulative number of individual samples dropped due to overruns.
    pub fn dropped_samples(&self) -> u64 {
        self.dropped_samples.load(Ordering::Relaxed)
    }

    /// Returns `true` if the producer half has been dropped.
    pub fn is_abandoned(&self) -> bool {
        self.consumer.is_abandoned()
    }
}
