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

/// The tests count one at a time, as all the threads share the counts.
static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_wide_specification_is_held_once() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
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

    // A member of the syntax tree, which every type of members has many of:
    // 664 bytes until the single values of a string (24 more), the values
    // of a REAL (8 more, as they are boxed), and the JER encoding
    // instructions (8 more, boxed too).
    assert!(
        std::mem::size_of::<asnkit_compiler::ast::Member>() <= 704,
        "{}",
        std::mem::size_of::<asnkit_compiler::ast::Member>()
    );
}

/// One value of many integers given once for a dummy value, which the
/// compiler held in six copies at once, 226 bytes an integer, so that one
/// of 4 194 303, the limit then, took 1.8 GB.
#[test]
fn a_large_value_given_for_a_dummy_is_held_in_few_copies() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = 200_000;
    let items: Vec<String> = (0..count).map(|at| (at % 100).to_string()).collect();
    let input = asnkit_compiler::Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP {{L, L:d}} ::= SEQUENCE {{ a L DEFAULT d }}\n\
         L ::= SEQUENCE OF INTEGER\nS ::= P {{L, {{{}}}}}\nEND\n",
        items.join(", ")
    ));
    let before = LIVE.load(Ordering::Relaxed);

    PEAK.store(before, Ordering::Relaxed);

    let compiled = asnkit_compiler::compile_to_asni(&input).unwrap();
    let per_item = (PEAK.load(Ordering::Relaxed) - before) / count;

    drop(compiled);

    assert!(per_item <= 210, "{per_item} bytes an integer");
}

/// One value in braces of many values in braces given once for a dummy
/// value, `{ { a 0, b 0 }, ... }`, three parts each: the default it is put
/// in took 1.2 KB a part, as the readable form of the compiled
/// specification, of a map for each value in braces, was held whole
/// before it was made compact, and the value was copied once more for the
/// defaults of the type, so that one of 690 000 such values, under the
/// limit of 2 097 152 parts, aborted out of memory (A5 of review 7).
#[test]
fn a_value_in_braces_given_for_a_dummy_is_held_in_few_copies() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = 100_000;
    let items: Vec<String> = (0..count)
        .map(|at| format!("{{ a {at}, b {at} }}"))
        .collect();
    let input = asnkit_compiler::Input::String(format!(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nE ::= SEQUENCE {{ a INTEGER, b INTEGER }}\n\
         L ::= SEQUENCE OF E\nP {{L:v}} ::= SEQUENCE {{ m L DEFAULT v }}\nX ::= P {{{{{}}}}}\nEND\n",
        items.join(", ")
    ));
    let before = LIVE.load(Ordering::Relaxed);

    PEAK.store(before, Ordering::Relaxed);

    let compiled = asnkit_compiler::compile_to_asni(&input).unwrap();
    let per_part = (PEAK.load(Ordering::Relaxed) - before) / (3 * count);

    drop(compiled);

    assert!(per_part <= 420, "{per_part} bytes a part");
}

/// Members taken in by `COMPONENTS OF`, in a specification with a type
/// given actual parameters, of which all the modules were copied once
/// parameterized types were what they are with them, so that the values
/// in them were checked in the copy as the modules were resolved; and all
/// the types were copied again as their constraints were worked out. Each
/// doubled what the compiler held at most, so that types of `COMPONENTS OF`
/// that 2.0.0-rc8 compiled in 2 GiB did not compile under its limit.
#[test]
fn members_taken_in_are_held_once() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let types = 200;
    let members: Vec<String> = (0..100).map(|m| format!("m{m} INTEGER (0..5)")).collect();
    let mut text = format!(
        "W DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP {{T}} ::= SEQUENCE {{ t T }}\n\
         Q ::= P {{INTEGER}}\nV ::= SEQUENCE {{ {} }}\n",
        members.join(", ")
    );

    for t in 0..types {
        text.push_str(&format!(
            "X{t} ::= SEQUENCE {{ COMPONENTS OF V, z BOOLEAN }}\n"
        ));
    }

    text.push_str("END\n");

    let input = asnkit_compiler::Input::String(text);
    let before = LIVE.load(Ordering::Relaxed);

    PEAK.store(before, Ordering::Relaxed);

    let compiled = asnkit_compiler::compile_to_asni(&input).unwrap();
    let per_member = (PEAK.load(Ordering::Relaxed) - before) / (types * 101);

    drop(compiled);

    assert!(per_member <= 1_600, "{per_member} bytes a member");
}

/// A value given for a dummy value that is put in the constraints of many
/// members, by reference or in braces, which was copied into each of them,
/// twice, so that one of 100 000 integers in the constraints of 150 or 100
/// members ran out of memory (A6 of review 7), where 2.0.0-rc8 compiled
/// them. It is held once.
#[test]
fn a_value_given_for_a_dummy_in_constraints_is_held_once() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = 20_000;
    let members = 50;
    let items: Vec<String> = (0..count).map(|at| (at % 100).to_string()).collect();
    let list: Vec<String> = (0..members).map(|m| format!("m{m} L (v)")).collect();

    for given in [
        format!("big L ::= {{{}}}\nS ::= P {{big}}", items.join(", ")),
        format!("S ::= P {{{{{}}}}}", items.join(", ")),
    ] {
        let input = asnkit_compiler::Input::String(format!(
            "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nL ::= SEQUENCE OF INTEGER\n\
             P {{L:v}} ::= SEQUENCE {{ {} }}\n{given}\nEND\n",
            list.join(", ")
        ));
        let before = LIVE.load(Ordering::Relaxed);

        PEAK.store(before, Ordering::Relaxed);

        let compiled = asnkit_compiler::compile_to_asni_with_warnings(
            &input,
            &asnkit_compiler::CompileOptions::default(),
        )
        .unwrap();
        let per_item = (PEAK.load(Ordering::Relaxed) - before) / count;

        drop(compiled);

        assert!(per_item <= 400, "{per_item} bytes an integer");
    }
}

/// A type given actual parameters that are types given them in one
/// another, which is one large type assignment: the readable form of its
/// compiled specification was held whole before it was made compact, two
/// to three times what the compact form takes, so that types that
/// 2.0.0-rc8 compiled in 1.2 GB took 1.1 GB (A7 of review 7).
#[test]
fn a_large_type_assignment_is_written_compact_at_once() {
    let _one = ONE_AT_A_TIME
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let count = 12;
    let mut text = String::from(
        "M DEFINITIONS AUTOMATIC TAGS ::= BEGIN\nP0 {T} ::= SEQUENCE { f0 T, f1 T }\n",
    );

    for i in 1..count {
        text += &format!(
            "P{i} {{T}} ::= SEQUENCE {{ a P{}{{T}}, b P{}{{T}} }}\n",
            i - 1,
            i - 1
        );
    }

    text += &format!("X ::= P{} {{INTEGER}}\nEND\n", count - 1);

    let input = asnkit_compiler::Input::String(text);
    let before = LIVE.load(Ordering::Relaxed);

    PEAK.store(before, Ordering::Relaxed);

    let compiled = asnkit_compiler::compile_to_asni(&input).unwrap();
    let per_member = (PEAK.load(Ordering::Relaxed) - before) / (1 << (count + 1));

    drop(compiled);

    assert!(per_member <= 2_000, "{per_member} bytes a member");
}
