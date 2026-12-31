import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, test } from "node:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  connectHistory, createSession, deleteSession, disconnectHistory, openSession, refreshHistory,
} from "../src/api/tauri/history.ts";
import { listRuns, loadRun, loadRunEvents } from "../src/api/tauri/runs.ts";
import { collectUsage, formatDuration, formatUsage } from "../src/state/runMetrics.ts";

beforeEach(() => { globalThis.window = { crypto: webcrypto }; });
afterEach(() => { clearMocks(); delete globalThis.window; });

test("history IPC keeps credentials on the connection and passes only the expected fields", async () => {
  const connectionId = "window-login";
  const sessionId = "session-1";
  const credentials = { apiUrl: "https://api.example.test", userId: "owner", accessToken: "current" };
  const sessions = [{ id: sessionId, title: "标题", model: "model" }];
  const exchanges = [{ user: "问题", assistant: "回答", metrics: { durationMs: 0, usage: null } }];
  const calls = [];
  mockIPC((command, args) => {
    calls.push([command, args]);
    return {
      session_connect: sessions, session_create: sessionId, session_open: exchanges, session_delete: true,
    }[command];
  });

  assert.deepEqual(await connectHistory(connectionId, { ...credentials, refreshToken: "private" }), sessions);
  await refreshHistory(connectionId, "updated");
  assert.equal(await createSession(connectionId), sessionId);
  assert.deepEqual(await openSession(connectionId, sessionId), exchanges);
  assert.equal(await deleteSession(connectionId, sessionId), true);
  await disconnectHistory(connectionId);

  assert.deepEqual(calls, [
    ["session_connect", { connectionId, ...credentials }],
    ["session_refresh", { connectionId, accessToken: "updated" }],
    ["session_create", { connectionId }],
    ["session_open", { connectionId, sessionId }],
    ["session_delete", { connectionId, sessionId }],
    ["session_disconnect", { connectionId }],
  ]);
});

test("history IPC propagates a failed load and a missing session without retrying", async () => {
  const calls = [];
  mockIPC(command => {
    calls.push(command);
    if (command === "session_open") throw new Error("读取失败");
    return false;
  });
  await assert.rejects(openSession("connection", "session"), /读取失败/);
  assert.equal(await deleteSession("connection", "session"), false);
  assert.deepEqual(calls, ["session_open", "session_delete"]);
});

test("run history reads use the connection and explicitly requested resource", async () => {
  const calls = [];
  mockIPC((command, args) => { calls.push([command, args]); });
  await listRuns("login", "q");
  await loadRun("login", "run");
  await loadRunEvents("login", "run");
  await loadRunEvents("login", "run", 30);
  assert.deepEqual(calls, [
    ["history_list_runs", { connectionId: "login", exchangeId: "q" }],
    ["history_load_run", { connectionId: "login", runId: "run" }],
    ["history_run_events", { connectionId: "login", runId: "run", cursor: 0 }],
    ["history_run_events", { connectionId: "login", runId: "run", cursor: 30 }],
  ]);
});

test("metrics distinguish missing and zero, and count reported summary requests exactly once", () => {
  assert.equal(formatDuration(null), "耗时未记录");
  assert.equal(formatDuration(0), "耗时 0 毫秒");
  assert.equal(formatDuration(1500), "耗时 1.50 秒");
  assert.equal(formatDuration(63400), "耗时 1 分 3 秒");
  assert.equal(formatUsage({ rounds: 3, usage: null }), "Token 用量未上报");
  assert.equal(formatUsage({ rounds: 2, usage: { reportedRounds: 1, totalTokens: 10 } }), "10 Token（仅 1/2 轮已上报）");
  const usage = { reportedRounds: 2, inputTokens: 240, outputTokens: 60, totalTokens: 300,
    summaryUsage: { requests: 2, reported: 1, tokens: { inputTokens: 300, outputTokens: 30, totalTokens: 330 } } };
  assert.equal(formatUsage({ rounds: 2, usage }), "630 Token · 输入 540 · 输出 90（仅 3/4 次请求已上报）");
  assert.equal(formatUsage({ rounds: 1, usage: { reportedRounds: 0, summaryUsage: usage.summaryUsage } }),
    "330 Token · 输入 300 · 输出 30（仅 1/3 次请求已上报）");
});

test("live usage matches the saved counters even with a summary and an interrupted round", () => {
  const usage = collectUsage([
    { metrics: { usage: { inputTokens: 57, outputTokens: 44, totalTokens: 101 } } },
    { metrics: { usage: { inputTokens: 183, outputTokens: 16, totalTokens: 199 },
      context: { summaryTokens: 60, summaryUsage: { requests: 1, reported: 1,
        tokens: { inputTokens: 300, outputTokens: 30, totalTokens: 330 } } } } },
    {},
  ]);
  assert.equal(formatUsage({ rounds: 3, usage }), "630 Token · 输入 540 · 输出 90（仅 3/4 次请求已上报）");
  const partial = collectUsage([{ metrics: { usage: { totalTokens: 6 } } }]);
  assert.equal(formatUsage({ rounds: 1, usage: partial }), "6 Token");
});
