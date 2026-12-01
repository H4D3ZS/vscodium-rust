//! Bounded event queue between the reader thread and the consumer.

use crate::types::Event;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Max queued events; oldest `Output` events are dropped first when full.
const MAX_EVENTS: usize = 4096;
/// Max bytes kept of one `output` event.
const MAX_OUTPUT_BYTES: usize = 16 * 1024;

#[derive(Default)]
pub struct EventQueue {
    q: Mutex<VecDeque<Event>>,
    cv: Condvar,
}

impl EventQueue {
    pub fn push(&self, mut ev: Event) {
        if let Event::Output { text, .. } = &mut ev {
            if text.len() > MAX_OUTPUT_BYTES {
                *text = format!("{}…", core_kit::clip(text, MAX_OUTPUT_BYTES));
            }
        }
        let mut q = self.q.lock().unwrap();
        if q.len() >= MAX_EVENTS {
            match q.iter().position(|e| matches!(e, Event::Output { .. })) {
                Some(i) => {
                    q.remove(i);
                }
                // Control events are never dropped, but the queue stays bounded.
                None if q.len() >= MAX_EVENTS * 2 => {
                    q.pop_front();
                }
                None => {}
            }
        }
        q.push_back(ev);
        self.cv.notify_one();
    }

    pub fn pop(&self) -> Option<Event> {
        self.q.lock().unwrap().pop_front()
    }

    pub fn pop_wait(&self, timeout: Duration) -> Option<Event> {
        let q = self.q.lock().unwrap();
        let (mut q, _) = self.cv.wait_timeout_while(q, timeout, |q| q.is_empty()).unwrap();
        q.pop_front()
    }
}
