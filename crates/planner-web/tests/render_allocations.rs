//! Heap allocations of one render (testing.md T9, tasks #68 and #166).
//!
//! `dhat::Alloc` is the global allocator of this test binary; one test function runs one
//! testing-mode `Profiler`, since dhat panics when two run at a time. For every template struct
//! on its typical fixture (`common::every_template`, plus the templates without input fields)
//! and for each page fixture of the benchmarks, a first `render_buffer` call sizes the buffer
//! (task #49), then `HeapStats` counts the allocations of the second. Target: at most one, the
//! output buffer.

#[global_allocator]
static ALLOC: dhat::Alloc = dhat::Alloc;

mod common;

use common::{CSRF, Variant, World};
use planner_web::templates as t;
use planner_web::website::render::render_buffer;

#[test]
fn a_render_allocates_at_most_once() {
    let volume = common::volume::Volume::new();
    let world = World::new(Variant::Typical);
    let w = &world;
    let mut counts: Vec<(&str, u64)> = Vec::with_capacity(128);
    let profiler = dhat::Profiler::builder().testing().build();
    // The counter sees an allocation: the check below is not vacuous.
    let before = dhat::HeapStats::get();
    let probe: Vec<u8> = std::hint::black_box(Vec::with_capacity(8));
    let after = dhat::HeapStats::get();
    drop(probe);
    dhat::assert_eq!(after.total_blocks - before.total_blocks, 1);
    macro_rules! count {
        ($name:expr, $template:expr) => {{
            let template = $template;
            drop(render_buffer(template).expect("render"));
            let before = dhat::HeapStats::get();
            let out = render_buffer(template).expect("render");
            let after = dhat::HeapStats::get();
            drop(out);
            counts.push(($name, after.total_blocks - before.total_blocks));
        }};
    }
    // Every template struct with a fixture, on its typical fixture (G8).
    macro_rules! typical {
        ($($test:ident, $text:literal => |$w:ident| $build:expr;)+) => {$(
            {
                let $w = w;
                count!(stringify!($test), &$build);
            }
        )+};
    }
    crate::every_template!(typical);
    count!("login", &t::layout::Login);
    count!(
        "admin_project_form",
        &t::admin::AdminProjectForm { csrf_token: CSRF }
    );
    count!(
        "token_secret",
        &t::tokens::TokenSecretFragment { secret: &w.secret }
    );
    // The benchmarked pages, at their volumes.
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
