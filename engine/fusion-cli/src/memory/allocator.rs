use std::{
    alloc::{GlobalAlloc, Layout, System},
    sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed},
};

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);
static PHASE_PEAK: AtomicUsize = AtomicUsize::new(0);
static MAX_BLOCK: AtomicUsize = AtomicUsize::new(0);
static KEY_MAX_BLOCK: AtomicUsize = AtomicUsize::new(0);
static KEY_BYTES: AtomicU64 = AtomicU64::new(0);
static MEASURING: AtomicBool = AtomicBool::new(false);

struct CountingAllocator;

// SAFETY: All requests use System with the original pointer and layout.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            allocated(0, layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            allocated(0, layout.size());
        }
        ptr
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let new = unsafe { System.realloc(ptr, layout, size) };
        if !new.is_null() {
            allocated(layout.size(), size);
        }
        new
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Relaxed);
        unsafe { System.dealloc(ptr, layout) };
    }
}

fn allocated(previous: usize, size: usize) {
    let live = if size >= previous {
        let growth = size - previous;
        LIVE.fetch_add(growth, Relaxed) + growth
    } else {
        let shrink = previous - size;
        LIVE.fetch_sub(shrink, Relaxed) - shrink
    };
    if MEASURING.load(Relaxed) {
        update_max(&PEAK, live);
        update_max(&PHASE_PEAK, live);
        update_max(&MAX_BLOCK, size);
        update_max(&KEY_MAX_BLOCK, size);
        // Count the full request even when realloc can grow in place.
        KEY_BYTES.fetch_add(size as u64, Relaxed);
    }
}

fn update_max(value: &AtomicUsize, new: usize) {
    if new > value.load(Relaxed) {
        value.fetch_max(new, Relaxed);
    }
}

pub(super) fn start() {
    MEASURING.store(true, Relaxed);
    PEAK.store(LIVE.load(Relaxed), Relaxed);
}

pub(super) fn begin_phase() {
    PHASE_PEAK.store(LIVE.load(Relaxed), Relaxed);
    MAX_BLOCK.store(0, Relaxed);
}

pub(super) fn begin_key() {
    KEY_BYTES.store(0, Relaxed);
    KEY_MAX_BLOCK.store(0, Relaxed);
}

pub(super) fn key() -> (u64, usize) {
    (KEY_BYTES.load(Relaxed), KEY_MAX_BLOCK.load(Relaxed))
}

pub(super) struct Heap {
    pub live: usize,
    pub peak: usize,
    pub max_block: usize,
}

pub(super) fn phase() -> Heap {
    Heap {
        live: LIVE.load(Relaxed),
        peak: PHASE_PEAK.load(Relaxed),
        max_block: MAX_BLOCK.load(Relaxed),
    }
}

pub(super) fn peak() -> usize {
    PEAK.load(Relaxed)
}
