import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, test } from "node:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import {
  connectHistory, createSession, deleteSession, disconnectHistory, openSession, refreshHistory,
} from "../src/api/tauri/history.ts";

beforeEach(() => { globalThis.window = { crypto: webcrypto }; });
afterEach(() => { clearMocks(); delete globalThis.window; });

test("history IPC keeps credentials on the connection and passes only the expected fields", async () => {
  const connectionId = "window-login";
  const sessionId = "session-1";
  const credentials = { apiUrl: "https://api.example.test", userId: "owner", accessToken: "current" };
  const sessions = [{ id: sessionId, title: "标题", model: "model" }];
  const exchanges = [{ user: "问题", assistant: "回答", events: [{ type: "roundStarted", runId: "run", round: 1 }] }];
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
