//! Lock-free SPSC ring buffer between the loopback worker and 48 kHz stereo consumers.

use std::sync::{Arc, Mutex};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::traits::{LOOPBACK_CHANNELS, LOOPBACK_SAMPLE_RATE_HZ};

/// Default SPSC ring buffer capacity: 1 second of 48 kHz stereo `f32` samples.
pub(crate) const LOOPBACK_RING_CAPACITY_SAMPLES: usize =
    (LOOPBACK_SAMPLE_RATE_HZ as usize) * (LOOPBACK_CHANNELS as usize);

/// Producer end owned exclusively by the loopback worker thread.
pub(crate) struct LoopbackRingProducer {
    producer: Producer<f32>,
}

impl LoopbackRingProducer {
    /// Pushes as many 48 kHz stereo interleaved samples as fit without blocking.
    ///
    /// Returns the number of samples written.
    pub(crate) fn push_interleaved(&mut self, samples: &[f32]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let aligned_len = samples.len() & !1;
        if aligned_len == 0 {
            return 0;
        }
        let avail_even = self.producer.slots() & !1;
        let to_write = aligned_len.min(avail_even);
        if to_write == 0 {
            return 0;
        }
        let (written, _) = self.producer.push_partial_slice(&samples[..to_write]);
        written.len()
    }
}

/// Shared consumer handle allowing lock-free SPSC reads via `&self`.
#[derive(Clone)]
pub(crate) struct LoopbackRingConsumer {
    inner: Arc<Mutex<Consumer<f32>>>,
}

impl LoopbackRingConsumer {
    /// Creates an empty ring buffer consumer/producer pair.
    pub(crate) fn new_pair(capacity_samples: usize) -> (LoopbackRingProducer, Self) {
        let cap = capacity_samples.max(2);
        let (producer, consumer) = RingBuffer::new(cap);
        (
            LoopbackRingProducer { producer },
            Self {
                inner: Arc::new(Mutex::new(consumer)),
            },
        )
    }

    /// Replaces the underlying SPSC ring consumer with a fresh one, returning its producer.
    pub(crate) fn reset(&self, capacity_samples: usize) -> LoopbackRingProducer {
        let cap = capacity_samples.max(2);
        let (producer, consumer) = RingBuffer::new(cap);
        if let Ok(mut guard) = self.inner.lock() {
            *guard = consumer;
        }
        LoopbackRingProducer { producer }
    }

    /// Pulls up to `out.len()` (stereo-aligned) 48 kHz `f32` samples into `out`.
    pub(crate) fn pull_48khz_stereo(&self, out: &mut [f32]) -> usize {
        let max_even = out.len() & !1;
        if max_even == 0 {
            return 0;
        }
        let Ok(mut consumer) = self.inner.lock() else {
            return 0;
        };
        let avail_even = (consumer.slots().min(max_even)) & !1;
        if avail_even == 0 {
            return 0;
        }
        let (popped, _) = consumer.pop_partial_slice(&mut out[..avail_even]);
        popped.len()
    }
}
