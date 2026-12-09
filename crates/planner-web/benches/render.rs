//! Render benchmarks of the WEBSITE pages (testing.md T9, task #68).
//!
//! Each benchmark renders one page fixture at the volumes of NFR-PERF-001 and NFR-PERF-005
//! (`tests/common/volume.rs`) through `render_buffer`, the path of the response helpers, and
//! reports the median time and, as the throughput, the output size in bytes. Run with
//! `cargo bench -p planner-web --bench render`; the per-page time budgets are the medians
//! measured on the baseline machine (`docs/benchmarks/`).

use std::hint::black_box;

use criterion::{Criterion, Throughput, criterion_group, criterion_main};
use planner_web::website::render::render_buffer;

#[path = "../tests/common/mod.rs"]
mod common;

fn render(c: &mut Criterion) {
    let volume = common::volume::Volume::new();
    let mut group = c.benchmark_group("render");
    macro_rules! bench {
        ($name:literal, $template:expr) => {{
            let template = $template;
            let bytes = render_buffer(template).expect("render").len();
            println!("{}: {bytes} bytes", $name);
            group.throughput(Throughput::Bytes(u64::try_from(bytes).expect("size")));
            group.bench_function($name, |b| {
                b.iter(|| render_buffer(black_box(template)).expect("render"));
            });
        }};
    }
    crate::for_each_page!(volume, bench);
    group.finish();
}

criterion_group!(benches, render);
criterion_main!(benches);
