//! Foundation F3: an effect instance costs no allocation per tick, whatever its arguments.
//! Review 2 of the library of effects measured 2,000 instances with one argument allocating
//! 6,183 times a frame (each instance's arguments cloned and sorted into a new value to find
//! its composition, every tick and frame) and a simulation mean of 10.9 ms against 0.98 ms with
//! no arguments. An instance's key is now worked out once when its arguments change and kept.
//!
//! The only test in this file, so the counting allocator sees no other test's threads.

use specula::vfx::{Vfx, Wanted};
use specula::world::{Shape, SpawnSpec, World};
use specula_core::Json;
use specula_scintilla::VfxSpec;
use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

struct Counting;

static ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

// SAFETY: forwards every call to the system allocator unchanged; only counts allocations.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as our caller's.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: same contract as our caller's.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        ALLOCATIONS.fetch_add(1, Ordering::Relaxed);
        // SAFETY: same contract as our caller's.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Composes what the library asks for here (a worker does it in the engine): the test's own
/// stand-in for the engine's offload, through the library's public answer.
fn compose_wanted(vfx: &mut Vfx) {
    loop {
        let wanted = vfx.library.take_wanted();
        if wanted.is_empty() {
            return;
        }
        for w in wanted {
            match w {
                Wanted::Compose { epoch, slot, name, args, .. } => {
                    let c = specula_effectus::compose_word(&name, args.as_ref(), None).expect("composes");
                    vfx.library.arrived(epoch, slot, Ok((Arc::new(c.effect.clone()), Arc::new(c))), 0.0);
                }
            }
        }
    }
}

#[test]
fn two_thousand_instances_with_arguments_allocate_nothing_over_a_hundred_ticks() {
    let mut world = World::default();
    for i in 0..2000 {
        let mut s = SpawnSpec::new(Shape::Group);
        s.name = Some(format!("f{i:04}"));
        // One composition for all of them (a seed is each instance's own), and params that are
        // not the defaults for a tenth.
        let mut v = VfxSpec { args: Some(Json::parse(&format!(r#"{{"radius": 0.3, "seed": {i}}}"#)).unwrap()), ..VfxSpec::new("fire") };
        if i % 10 == 0 {
            v.params.size = 1.5;
        }
        s.vfx = Some(v);
        world.spawn(s, "t").unwrap();
    }
    let dir = std::env::temp_dir().join(format!("specula-effects-alloc-{}", std::process::id()));
    let mut vfx = Vfx::new(&dir);
    let mut t = 0.0;
    // Warm: the first ticks work every key out, compose, check, and make the tracks.
    for _ in 0..3 {
        t += 1.0 / 60.0;
        vfx.tick(&world, 0, t);
        compose_wanted(&mut vfx);
    }
    assert_eq!(vfx.library.held(), 1, "one composition for 2,000 instances");
    assert_eq!(vfx.library.composing(), 0);
    let keys = vfx.library.keys_computed;
    assert_eq!(keys, 2000, "each instance's key was worked out once");
    let before = ALLOCATIONS.load(Ordering::Relaxed);
    for _ in 0..100 {
        t += 1.0 / 60.0;
        vfx.tick(&world, 0, t);
    }
    let allocations = ALLOCATIONS.load(Ordering::Relaxed) - before;
    assert_eq!(allocations, 0, "100 ticks of 2,000 instances with arguments allocated {allocations} times");
    assert_eq!(vfx.library.keys_computed, keys, "no key worked out again");
}
