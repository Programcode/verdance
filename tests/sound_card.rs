//! What runs on the sound card's own thread must never ask for memory: waiting for it there is heard as a crackle.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use verdance::sound::{Mixer, State};

struct Counting;

thread_local!(static ASKED: Cell<u32> = const { Cell::new(0) });

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ASKED.with(|n| n.set(n.get() + 1));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static MEMORY: Counting = Counting;

#[test]
fn mixing_never_asks_for_memory() {
    let mut mixer = Mixer::new(48_000.0);
    let before = ASKED.with(Cell::get);
    let mut sum = 0.0;
    for i in 0..1_800u32 {
        let state = State {
            on: 1.0, air: 1.0, out: (i / 600 % 2) as f32, trees: 0.9, rain: 0.5, rush: 0.5, engine: 0.6, heat: 1.0, room: (i > 1_500) as u32 as f32,
            steps: i / 30, landings: i / 400, doors: i / 600, thunders: i / 200, thunder: [900.0, 0.2], shore: 3.0, runs: 0.5, gusts: [0.5; 2], force: 1.0, ..Default::default()
        };
        mixer.fill(&state, |l, r| sum += l.abs() + r.abs(), 800);
    }
    assert!(sum > 1.0, "there was nothing to hear");
    assert_eq!(ASKED.with(Cell::get) - before, 0, "memory was asked for while mixing");
}
