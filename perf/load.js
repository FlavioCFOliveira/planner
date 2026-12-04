// Load script of the performance test (docs/technical-spec/testing.md › Performance test, T4,
// T6; NFR-PERF-001…004), for k6 2.4.0.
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
//   list:   a Work Item page, a seeded Work Item's comments, the audit log (newest first),
//           the board
//
// Requests are tagged `kind: simple` or `kind: list` and named by operation (`op`). The pass
// criterion is the threshold on `http_req_duration{kind:simple}` (T6): k6 exits non-zero when
// it fails.
//
// Environment (all optional):
//   BASE_URL  server base URL                        default http://127.0.0.1:8080
//   SEED      manifest path, relative to this file   default ../target/perf/seed.json
//   RATE      requests per second                    default 200
//   DURATION  test duration                          default 15m
//   VUS       virtual users, one token each          default 100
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

// One parse per VU would copy the manifest into every VU: SharedArray keeps one copy.
const manifest = new SharedArray('manifest', () => [JSON.parse(open(SEED))]);
const tokens = new SharedArray('tokens', () => JSON.parse(open(SEED)).tokens);

if (VUS > tokens.length) {
  throw new Error(`VUS=${VUS} exceeds the ${tokens.length} seeded tokens`);
}
if (manifest[0].columns.doing === null || manifest[0].label_tag === null) {
  throw new Error('the seed needs at least 2 tags (a tag column and a label)');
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
  },
};

// Per-VU state (module scope is per VU).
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

// The cycle: [kind, op, request builder, id extractor]. A builder returns
// [method, path, body]; the extractor keeps the created id.
const STEPS = [
  ['simple', 'workitem_create', () => ['POST', '/workitems', {
    kind: 'task', title: `k6 task ${exec.vu.idInTest}-${cycle}`, desc: 'Created by the load test.',
  }], (body) => { wi = body.id; }],
  ['simple', 'workitem_read', () => ['GET', `/workitems/${wi}`, null]],
  ['simple', 'workitem_update', () => ['PATCH', `/workitems/${wi}`, {
    title: `k6 task ${exec.vu.idInTest}-${cycle} updated`,
  }]],
  ['simple', 'comment_create', () => ['POST', `/workitems/${wi}/comments`, {
    kind: 'PROGRESS', text: 'Load-test comment.',
  }]],
  ['simple', 'tag_apply', () => ['PUT', `/workitems/${wi}/tags/${manifest[0].label_tag}`, null]],
  ['list', 'workitem_list', () => ['GET',
    `/workitems?limit=50&after=${randomId(manifest[0].work_items) - 1}`, null]],
  ['simple', 'card_move', () => ['POST', `/boards/${manifest[0].board}/moves`, {
    wiid: wi, from: manifest[0].columns.open, to: manifest[0].columns.doing,
  }]],
  ['simple', 'workitem_close', () => ['POST', `/workitems/${wi}/close`, null]],
  ['simple', 'workitem_reopen', () => ['POST', `/workitems/${wi}/reopen`, null]],
  ['simple', 'workitem_read_seeded', () => ['GET',
    `/workitems/${randomId(manifest[0].work_items)}`, null]],
  ['list', 'comment_list', () => ['GET',
    `/workitems/${randomId(manifest[0].work_items)}/comments?limit=50`, null]],
  ['simple', 'sprint_create', () => ['POST', '/sprints', {
    name: `k6 ${exec.vu.idInTest}-${cycle}-${Date.now()}`, startdt: today(), enddt: inDays(13),
  }], (body) => { sprint = body.id; }],
  ['simple', 'sprint_activate', () => ['POST', `/sprints/${sprint}/activate`, null]],
  ['simple', 'sprint_close', () => ['POST', `/sprints/${sprint}/close`, null]],
  ['list', 'audit_list', () => ['GET', '/audit?limit=50&order=desc', null]],
  ['simple', 'release_create', () => ['POST', '/releases', {
    name: `k6 ${exec.vu.idInTest}-${cycle}-${Date.now()}`, plandt: inDays(30),
  }], (body) => { release = body.id; }],
  ['simple', 'release_release', () => ['POST', `/releases/${release}/release`, {
    releaseddt: today(),
  }]],
  ['list', 'board_read', () => ['GET', `/boards/${manifest[0].board}`, null]],
  ['simple', 'workitem_delete', () => ['DELETE', `/workitems/${wi}`, null]],
];

export default function () {
  const token = tokens[(exec.vu.idInTest - 1) % tokens.length];
  const project = manifest[0].projects[token.projects[cycle % token.projects.length]];
  const [kind, op, build, keep] = STEPS[step];
  const [method, path, body] = build();
  const params = {
    headers: {
      Authorization: `Bearer ${token.secret}`,
      'X-Device-Id': token.device,
      'Content-Type': 'application/json',
    },
    tags: { kind, op, name: op },
  };
  const res = http.request(method, `${BASE}/projects/${project}${path}`,
    body === null ? null : JSON.stringify(body), params);
  const ok = check(res, { [`${op} 2xx`]: (r) => r.status >= 200 && r.status < 300 });
  if (ok && keep) {
    keep(res.json());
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
