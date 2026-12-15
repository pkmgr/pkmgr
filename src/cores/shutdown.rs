use std::sync::atomic::{AtomicBool, Ordering};

static REQUESTED: AtomicBool = AtomicBool::new(false);

pub fn request() {
    REQUESTED.store(true, Ordering::Release);
}

pub fn is_requested() -> bool {
    REQUESTED.load(Ordering::Acquire)
}
