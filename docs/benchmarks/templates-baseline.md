# WEBSITE render benchmarks: baseline

Render time and heap allocations of the six WEBSITE page fixtures, before optimisation
([testing.md](../technical-spec/testing.md#website-render-tests) T9, task #68). The results after
optimisation go to [templates.md](templates.md).

## Environment

| Item | Value |
|------|-------|
| Machine | Raspberry Pi 5 Model B Rev 1.1, aarch64, 4 × Cortex-A76 (CPU part `0xd0b`) at up to 2.4 GHz, governor `ondemand`, 15 GiB RAM (`free -h`) — the T9 baseline machine |
| OS | Debian GNU/Linux 12 (bookworm), kernel 6.12.115+rpt-rpi-2712 |
| Toolchain | rustc 1.100.0 (0ef1bc386 2026-11-09), cargo 1.100.0 |
| Profile | `bench` (inherits `release`: `lto = "fat"`, `codegen-units = 1`) |
| Harness | criterion 0.8.2, default configuration: 3 s warm-up, 100 samples, 5 s target measurement |
| Command | `cargo bench -p planner-web --bench render` |
| Code | branch `feature/4-askama-templates-for-the-website-create-test-and-o`, parent commit `75f4379` plus the task #68 benchmark |
| Date | 2026-12-01; the machine was not idle (load average about 2 at the start), so the variance below includes background load |

## Fixtures

`crates/planner-web/tests/common/volume.rs`, at the volumes of NFR-PERF-001 and NFR-PERF-005;
each page renders through `render_buffer`, the path of the response helpers.

| Benchmark | Page |
|-----------|------|
| `wi_list_200` | Work Item list, 200 rows, 50 Sprint and 20 Release filter options |
| `wi_detail_100_comments` | Work Item detail with 4 tags, 10 children and 100 comments |
| `board_6x50` | Board of 6 columns (`open`, 4 tag columns, `closed`) × 50 cards |
| `gantt_10000_rows` | Gantt chart of 10,000 rows (planned and history bars), 50 Sprints, 20 Releases, 730-day axis |
| `audit_200` | Project audit page of 200 entries |
| `projects_500` | Project list of 500 projects |

## Results

Times in µs, from `target/criterion/render/<benchmark>/new/estimates.json`; CI is the 95 %
confidence interval of the median. Allocations: heap blocks allocated by the second render of
the fixture (`cargo test -p planner-web --test render_allocations`, dhat 0.3.3 testing mode).

| Benchmark | Median | Median CI | Mean | Std. dev. | Output bytes | Allocations |
|-----------|-------:|-----------|-----:|----------:|-------------:|------------:|
| `wi_list_200` | 194.40 | 194.36 – 194.46 | 195.90 | 6.70 | 80,988 | 1 |
| `wi_detail_100_comments` | 86.26 | 86.23 – 86.28 | 86.32 | 0.36 | 52,807 | 1 |
| `board_6x50` | 101.00 | 100.86 – 101.21 | 101.91 | 4.07 | 121,916 | 1 |
| `gantt_10000_rows` | 3,682.87 | 3,681.25 – 3,684.76 | 3,689.07 | 25.92 | 3,645,129 | 1 |
| `audit_200` | 119.51 | 119.14 – 119.72 | 119.53 | 1.04 | 30,831 | 1 |
| `projects_500` | 46.51 | 46.50 – 46.52 | 46.54 | 0.20 | 42,661 | 1 |

Every page meets the T9 allocation target already: one allocation, the output buffer.
