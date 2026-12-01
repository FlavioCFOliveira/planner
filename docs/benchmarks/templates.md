# WEBSITE render benchmarks: budgets

Render time and heap allocations of the six WEBSITE page fixtures, measured with the machine idle
([testing.md](../technical-spec/testing.md#website-render-tests) T9, task #69). The medians below
are the per-page time budgets of T9. The measurements before this run are in
[templates-baseline.md](templates-baseline.md).

No optimisation was made: task #68 found every page already at one allocation per render, the
output buffer, so the code measured here is the code of the baseline.

## Environment

| Item | Value |
|------|-------|
| Machine | Raspberry Pi 5 Model B Rev 1.1, aarch64, 4 × Cortex-A76 (CPU part `0xd0b`) at up to 2.4 GHz, governor `ondemand`, 15 GiB RAM (`free -h`) — the T9 baseline machine |
| OS | Debian GNU/Linux 12 (bookworm), kernel 6.12.115+rpt-rpi-2712 |
| Toolchain | rustc 1.100.0 (0ef1bc386 2026-11-09), cargo 1.100.0 (3acc79c0c 2026-11-05) |
| Profile | `bench` (inherits `release`: `lto = "fat"`, `codegen-units = 1`) |
| Harness | criterion 0.8.2, default configuration: 3 s warm-up, 100 samples, 5 s target measurement |
| Command | `cargo bench -p planner-web --bench render`, one run |
| Code | branch `feature/4-askama-templates-for-the-website-create-test-and-o`, commit `006e506` |
| Date | 2026-12-01 |
| Load average (1, 5, 15 min) | before: 0.46, 1.18, 0.82; after: 0.80, 1.14, 0.83 (`uptime`) |

## Fixtures

The fixtures of [templates-baseline.md](templates-baseline.md#fixtures), unchanged:
`crates/planner-web/tests/common/volume.rs`, at the volumes of NFR-PERF-001 and NFR-PERF-005, each
page rendered through `render_buffer`.

## Results

Times in µs, from `target/criterion/render/<benchmark>/new/estimates.json`; CI is the 95 %
confidence interval of the median. Allocations: heap blocks allocated by the second render of
the fixture (`cargo test -p planner-web --test render_allocations`, dhat 0.3.3 testing mode; the
test passes).

| Benchmark | Median (budget) | Median CI | Mean | Std. dev. | Output bytes | Allocations |
|-----------|----------------:|-----------|-----:|----------:|-------------:|------------:|
| `wi_list_200` | 194.49 | 194.42 – 194.59 | 194.90 | 1.03 | 80,988 | 1 |
| `wi_detail_100_comments` | 86.31 | 86.30 – 86.34 | 86.57 | 0.87 | 52,807 | 1 |
| `board_6x50` | 100.81 | 100.79 – 100.83 | 100.99 | 0.41 | 121,916 | 1 |
| `gantt_10000_rows` | 3,681.25 | 3,679.76 – 3,682.89 | 3,686.14 | 18.20 | 3,645,129 | 1 |
| `audit_200` | 119.46 | 119.27 – 119.69 | 119.41 | 0.73 | 30,831 | 1 |
| `projects_500` | 46.54 | 46.54 – 46.55 | 46.56 | 0.07 | 42,661 | 1 |

## Comparison with the baseline

| Benchmark | Baseline median | Median | Difference |
|-----------|----------------:|-------:|-----------:|
| `wi_list_200` | 194.40 | 194.49 | +0.05 % |
| `wi_detail_100_comments` | 86.26 | 86.31 | +0.06 % |
| `board_6x50` | 101.00 | 100.81 | −0.19 % |
| `gantt_10000_rows` | 3,682.87 | 3,681.25 | −0.04 % |
| `audit_200` | 119.51 | 119.46 | −0.04 % |
| `projects_500` | 46.51 | 46.54 | +0.06 % |

Every median is within 0.2 % of the baseline; criterion classed each change as no change or
within its noise threshold. The code is the same, so this is no change. The idle machine lowered
the spread: the standard deviation fell from 6.70 to 1.03 µs on `wi_list_200`, from 4.07 to
0.41 µs on `board_6x50` and from 25.92 to 18.20 µs on `gantt_10000_rows`. Output sizes and
allocation counts are identical.
