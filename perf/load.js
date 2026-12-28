// Load script of the performance test (docs/technical-spec/testing.md › Performance test, T4,
// T6; NFR-PERF-001…004, NFR-PERF-006), for k6 2.4.0.
//
// Reads the manifest written by the seeder (`cargo run -p planner-testkit --bin seed`, T11):
// one token per virtual user (VU), the projects each token may write, and the board ids.
// Each iteration is exactly one request, so the constant arrival rate is the request rate.
// Each VU walks a fixed cycle on one of its projects (next project at every cycle):
//
//   simple: create, read, update a Work Item; comment it; apply a label tag; move its card
//           from `open` to the tag column; close and reopen it; read a seeded Work Item;
//           create, activate and close a Sprint; create and release a Release; delete the
//           Work Item
//   list:   a Work Item page at a random offset, a seeded Work Item's comments, the audit log
//           (newest first), the board
//
// Uniform load (NFR-PERF-006): the VUs do not walk the cycle in lockstep. Each VU starts at its
// own offset in the cycle, drawn by a seeded PRNG (OFFSET_SEED) as a random permutation of a
// balanced assignment, so every step is the starting point of VUS/19 VUs (rounded up or down)
// and the operation mix is uniform from the first second. `setup()` replays, for each VU, the
// steps before its offset (create the Work Item, the Sprint, the Release it needs), tagged
// `kind: setup`, before the measured scenario starts; it logs the seed, the offset of every VU
// and the instant the scenario starts. The same OFFSET_SEED gives the same offsets.
//
// Requests are tagged `kind: simple` or `kind: list` and named by operation (`op`). The pass
// criteria (T6, NFR-PERF-002, NFR-PERF-003) are thresholds, and k6 exits non-zero when one
// fails: `http_req_duration{kind:simple}` p95 < 200 ms; no dropped iteration (every request
// the constant arrival rate calls for is sent); and no error (`http_req_failed` rate 0). A
// request is failed when it gets no response (connection error, timeout: status 0), a 5xx, or
// any status outside 2xx that EXPECTED_4XX does not list for its operation.
//
// Environment (all optional):
//   BASE_URL  server base URL                        default http://127.0.0.1:8080
//   SEED      manifest path, relative to this file   default ../target/perf/seed.json
//   RATE      requests per second                    default 200
//   DURATION  test duration                          default 15m
//   VUS       virtual users, one token each          default 100
//   OFFSET_SEED  seed of the per-VU cycle offsets    default 127
//
// With VUS at most the seeder's --owner-groups, no two VUs act on the same project, so one
// VU's Sprint activation never meets another's active Sprint (FR-SPR-008).

import http from 'k6/http';
import { check } from 'k6';
import exec from 'k6/execution';
import { SharedArray } from 'k6/data';

const BASE = `${(__ENV.BASE_URL || 'http://127.0.0.1:8080').replace(/\/+$/, '')}/api/v1`;
const SEED = __ENV.SEED || '../target/perf/seed.json';
const RATE = Number(__ENV.RATE || 200);
const DURATION = __ENV.DURATION || '15m';
const VUS = Number(__ENV.VUS || 100);
const OFFSET_SEED = Number(__ENV.OFFSET_SEED || 127);

// One parse per VU would copy the manifest into every VU: SharedArray keeps one copy.
const manifest = new SharedArray('manifest', () => [JSON.parse(open(SEED))]);
const tokens = new SharedArray('tokens', () => JSON.parse(open(SEED)).tokens);
// k6 decodes a SharedArray element again on every access: at the full volume, one
// `manifest[0]` costs about 8 ms of CPU (docs/benchmarks/performance.md, full-volume run of
// 2026-12-08). Read it once per VU; the requests sent are unchanged.
const M = manifest[0];

if (VUS > tokens.length) {
  throw new Error(`VUS=${VUS} exceeds the ${tokens.length} seeded tokens`);
}
if (M.columns.doing === null || M.label_tag === null) {
  throw new Error('the seed needs at least 2 tags (a tag column and a label)');
}
if (!Number.isInteger(OFFSET_SEED) || OFFSET_SEED < 0 || OFFSET_SEED > 0xffffffff) {
  throw new Error(`OFFSET_SEED=${__ENV.OFFSET_SEED} is not an integer in [0, 2^32)`);
}

export const options = {
  scenarios: {
    load: {
      executor: 'constant-arrival-rate',
      rate: RATE,
      timeUnit: '1s',
      duration: DURATION,
      preAllocatedVUs: VUS,
      maxVUs: VUS,
    },
  },
  thresholds: {
    'http_req_duration{kind:simple}': ['p(95)<200'],
    // NFR-PERF-002: 0 % dropped. k6 counts an iteration as dropped when the arrival rate
    // calls for it and no VU is free to run it.
    dropped_iterations: ['count==0'],
    // NFR-PERF-002: 0 % errors (see EXPECTED_4XX).
    http_req_failed: ['rate==0'],
  },
  // setup() sends each replay step to all the VUs that need it at once.
  batch: VUS,
  batchPerHost: VUS,
  setupTimeout: '5m',
};

// Per-VU state (module scope is per VU), taken from setup() at the first iteration.
let started = false;
let step = 0;
let cycle = 0;
let wi = null;
let sprint = null;
let release = null;

function today() {
  return new Date().toISOString().slice(0, 10);
}

function inDays(days) {
  return new Date(Date.now() + days * 86400000).toISOString().slice(0, 10);
}

function randomId(max) {
  return 1 + Math.floor(Math.random() * max);
}

// The cycle: [kind, op, request builder, id extractor]. A builder takes the VU state
// `s` = {vu, cycle, wi, sprint, release} and returns [method, path, body]; the extractor
// stores the created id in `s`.
const STEPS = [
  ['simple', 'workitem_create', (s) => ['POST', '/workitems', {
    kind: 'task', title: `k6 task ${s.vu}-${s.cycle}`, desc: 'Created by the load test.',
  }], (s, body) => { s.wi = body.id; }],
  ['simple', 'workitem_read', (s) => ['GET', `/workitems/${s.wi}`, null]],
  ['simple', 'workitem_update', (s) => ['PATCH', `/workitems/${s.wi}`, {
    title: `k6 task ${s.vu}-${s.cycle} updated`,
  }]],
  ['simple', 'comment_create', (s) => ['POST', `/workitems/${s.wi}/comments`, {
    kind: 'PROGRESS', text: 'Load-test comment.',
  }]],
  ['simple', 'tag_apply', (s) => ['PUT',
    `/workitems/${s.wi}/tags/${M.label_tag}`, null]],
  ['list', 'workitem_list', () => ['GET',
    `/workitems?limit=50&offset=${randomId(M.work_items) - 1}`, null]],
  ['simple', 'card_move', (s) => ['POST', `/boards/${M.board}/moves`, {
    wiid: s.wi, from: M.columns.open, to: M.columns.doing,
  }]],
  ['simple', 'workitem_close', (s) => ['POST', `/workitems/${s.wi}/close`, null]],
  ['simple', 'workitem_reopen', (s) => ['POST', `/workitems/${s.wi}/reopen`, null]],
  ['simple', 'workitem_read_seeded', () => ['GET',
    `/workitems/${randomId(M.work_items)}`, null]],
  ['list', 'comment_list', () => ['GET',
    `/workitems/${randomId(M.work_items)}/comments?limit=50`, null]],
  ['simple', 'sprint_create', (s) => ['POST', '/sprints', {
    name: `k6 ${s.vu}-${s.cycle}-${Date.now()}`, startdt: today(), enddt: inDays(13),
  }], (s, body) => { s.sprint = body.id; }],
  ['simple', 'sprint_activate', (s) => ['POST', `/sprints/${s.sprint}/activate`, null]],
  ['simple', 'sprint_close', (s) => ['POST', `/sprints/${s.sprint}/close`, null]],
  ['list', 'audit_list', () => ['GET', '/audit?limit=50&order=desc', null]],
  ['simple', 'release_create', (s) => ['POST', '/releases', {
    name: `k6 ${s.vu}-${s.cycle}-${Date.now()}`, plandt: inDays(30),
  }], (s, body) => { s.release = body.id; }],
  ['simple', 'release_release', (s) => ['POST', `/releases/${s.release}/release`, {
    releaseddt: today(),
  }]],
  ['list', 'board_read', () => ['GET', `/boards/${M.board}`, null]],
  ['simple', 'workitem_delete', (s) => ['DELETE', `/workitems/${s.wi}`, null]],
];

// The refusals the cycle provokes on purpose (NFR-PERF-002: an expected refusal is not an
// error), as operation -> 4xx statuses. None today: every step of the cycle expects 2xx, so
// any 4xx, like any 5xx or missing response, counts in `http_req_failed` and fails the run.
const EXPECTED_4XX = {};

for (const [op, statuses] of Object.entries(EXPECTED_4XX)) {
  if (!STEPS.some((st) => st[1] === op) || !statuses.every((c) => c >= 400 && c < 500)) {
    throw new Error(`EXPECTED_4XX: ${op} is not a step or lists a status outside 4xx`);
  }
}

// One response callback per operation: 2xx plus its expected refusals are not failures.
const EXPECTED = Object.fromEntries(STEPS.map(([, op]) => [op,
  http.expectedStatuses({ min: 200, max: 299 }, ...(EXPECTED_4XX[op] || []))]));

// mulberry32: a small seeded PRNG, so the offsets do not depend on Math.random (which the
// request builders keep using, unseeded, for the seeded Work Item ids).
function prng(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

// OFFSETS[i] is the first step of VU i + 1: step k for VUS/19 VUs (rounded), in a random
// order (Fisher-Yates). Computed identically in every VU and in setup().
const OFFSETS = (() => {
  const next = prng(OFFSET_SEED);
  const offsets = Array.from({ length: VUS }, (_, i) => i % STEPS.length);
  for (let i = offsets.length - 1; i > 0; i -= 1) {
    const j = Math.floor(next() * (i + 1));
    [offsets[i], offsets[j]] = [offsets[j], offsets[i]];
  }
  return offsets;
})();

function request(s, index, kind) {
  const token = tokens[(s.vu - 1) % tokens.length];
  const project = M.projects[token.projects[s.cycle % token.projects.length]];
  const [, op, build] = STEPS[index];
  const [method, path, body] = build(s);
  return {
    method,
    url: `${BASE}/projects/${project}${path}`,
    body: body === null ? null : JSON.stringify(body),
    params: {
      headers: {
        Authorization: `Bearer ${token.secret}`,
        'X-Device-Id': token.device,
        'Content-Type': 'application/json',
      },
      tags: { kind, op, name: op },
      responseCallback: EXPECTED[op],
    },
  };
}

// Brings every VU to the state its offset needs: the steps before the offset, replayed in
// cycle 0, one batch per step across the VUs. Any refusal aborts the test.
export function setup() {
  const states = OFFSETS.map((offset, i) => ({
    vu: i + 1, offset, cycle: 0, wi: null, sprint: null, release: null,
  }));
  for (let index = 0; index < STEPS.length - 1; index += 1) {
    const due = states.filter((s) => s.offset > index);
    if (due.length === 0) {
      continue;
    }
    const responses = http.batch(due.map((s) => request(s, index, 'setup')));
    due.forEach((s, n) => {
      const res = responses[n];
      const op = STEPS[index][1];
      const created = res.status >= 200 && res.status < 300;
      if (!created && !(EXPECTED_4XX[op] || []).includes(res.status)) {
        throw new Error(`setup: ${op} for VU ${s.vu} returned ${res.status}`);
      }
      const keep = STEPS[index][3];
      if (created && keep) {
        keep(s, res.json());
      }
    });
  }
  const perStep = STEPS.map((_, k) => OFFSETS.filter((o) => o === k).length);
  console.log(`offsets: OFFSET_SEED=${OFFSET_SEED} per-step=${JSON.stringify(perStep)} `
    + `by-vu=${JSON.stringify(OFFSETS)}`);
  console.log(`scenario start: ${new Date().toISOString()}`);
  return { states };
}

export default function (data) {
  if (!started) {
    const s = data.states[exec.vu.idInTest - 1];
    step = s.offset;
    cycle = s.cycle;
    wi = s.wi;
    sprint = s.sprint;
    release = s.release;
    started = true;
  }
  const s = { vu: exec.vu.idInTest, cycle, wi, sprint, release };
  const [kind, op, , keep] = STEPS[step];
  const req = request(s, step, kind);
  const res = http.request(req.method, req.url, req.body, req.params);
  const ok = check(res, { [`${op} 2xx`]: (r) => r.status >= 200 && r.status < 300 });
  if (ok && keep) {
    keep(s, res.json());
    ({ wi, sprint, release } = s);
  }
  if (!ok && wi !== null && op !== 'workitem_delete') {
    // Skip to the deletion of this cycle's Work Item, so a refusal leaves nothing behind.
    step = STEPS.length - 1;
    return;
  }
  step += 1;
  if (step === STEPS.length || (!ok && wi === null)) {
    step = 0;
    cycle += 1;
    wi = null;
    sprint = null;
    release = null;
  }
}
