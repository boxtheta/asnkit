// Copyright (c) 2025 BoxTheta
//
// SPDX-License-Identifier: Apache-2.0

//! What the compiler holds at most, counted by the allocator of this test
//! alone, of a wide specification: types of a hundred members each, no
//! `COMPONENTS OF` and no parameters. At base (dc85a89) it was 5.2 KB of
//! the heap a member; the copy of the syntax tree the checks of values and
//! of objects read, and what those checks keep, were still held while the
//! compiled specification was written, 6.4 KB a member, so that 3400 such
//! types no longer compiled in 2 GiB; and the compiled specification was
//! held in three forms at once.

use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Counting;

static LIVE: AtomicUsize = AtomicUsize::new(0);
static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let live = LIVE.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();

        PEAK.fetch_max(live, Ordering::Relaxed);

        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        LIVE.fetch_sub(layout.size(), Ordering::Relaxed);

        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static COUNTING: Counting = Counting;

#[test]
fn a_wide_specification_is_held_once() {
    let types = 200;
    let members: Vec<String> = (0..100).map(|m| format!("m{m} INTEGER (0..5)")).collect();
    let mut text = String::from("W DEFINITIONS AUTOMATIC TAGS ::= BEGIN\n");

    for t in 0..types {
        text.push_str(&format!(
            "X{t} ::= SEQUENCE {{ {}, z BOOLEAN }}\n",
            members.join(", ")
        ));
    }

    text.push_str("END\n");

    let input = asnkit_compiler::Input::String(text);
    let before = LIVE.load(Ordering::Relaxed);

    PEAK.store(before, Ordering::Relaxed);

    let compiled = asnkit_compiler::compile_to_asni(&input).unwrap();
    let per_member = (PEAK.load(Ordering::Relaxed) - before) / (types * 101);

    drop(compiled);

    // 4.0 KB once the compiled specification is written one assignment
    // at a time, and what the checks read is let go of before.
    assert!(per_member <= 4_400, "{per_member} bytes a member");

    // A member of the syntax tree, which every type of members has many of.
    assert!(
        std::mem::size_of::<asnkit_compiler::ast::Member>() <= 664,
        "{}",
        std::mem::size_of::<asnkit_compiler::ast::Member>()
    );
}
