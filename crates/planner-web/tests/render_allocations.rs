//! Heap allocations of one render (testing.md T9, task #68).
//!
//! `dhat::Alloc` is the global allocator of this test binary; one test function runs one
//! testing-mode `Profiler`, since dhat panics when two run at a time. For each page fixture of
//! the benchmarks, a first `render_buffer` call sizes the buffer (task #49), then `HeapStats`
//! counts the allocations of the second. Target: at most one, the output buffer.

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

mod common;

use planner_web::website::render::render_buffer;

#[test]
fn a_render_allocates_at_most_once() {
    let volume = common::volume::Volume::new();
    let mut counts: Vec<(&str, u64)> = Vec::with_capacity(6);
    let profiler = dhat::Profiler::builder().testing().build();
    // The counter sees an allocation: the check below is not vacuous.
    let before = dhat::HeapStats::get();
    let probe: Vec<u8> = std::hint::black_box(Vec::with_capacity(8));
    let after = dhat::HeapStats::get();
    drop(probe);
    dhat::assert_eq!(after.total_blocks - before.total_blocks, 1);
    macro_rules! count {
        ($name:literal, $template:expr) => {{
            let template = $template;
            drop(render_buffer(template).expect("render"));
            let before = dhat::HeapStats::get();
            let out = render_buffer(template).expect("render");
            let after = dhat::HeapStats::get();
            drop(out);
            counts.push(($name, after.total_blocks - before.total_blocks));
        }};
    }
    crate::for_each_page!(volume, count);
    for (name, blocks) in &counts {
        println!("{name}: {blocks} allocation(s)");
    }
    dhat::assert!(
        counts.iter().all(|(_, blocks)| *blocks <= 1),
        "allocations per render: {counts:?}"
    );
    drop(profiler);
}
