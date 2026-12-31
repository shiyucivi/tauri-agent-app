import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, test } from "node:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { runAgent } from "../src/api/tauri/agent.ts";

beforeEach(() => { globalThis.window = { crypto: webcrypto }; });
afterEach(() => { clearMocks(); delete globalThis.window; });

function mockAgent(answer) {
  let channel;
  const cancellations = [];
  mockIPC((command, args) => {
    if (command === "agent_cancel") {
      cancellations.push(args.channelId);
      return;
    }
    assert.equal(command, "agent_run");
    channel = args.onEvent;
    return Promise.resolve(answer).then(answer => ({ answer, saved: null }));
  });
  return {
    get id() { return channel.id; },
    cancellations,
    emit(index, type, fields = {}) {
      const message = { runId: "test", type, ...fields };
      window.__TAURI_INTERNALS__.runCallback(channel.id, { index, message });
    },
    close(index) {
      window.__TAURI_INTERNALS__.runCallback(channel.id, { index, end: true });
      assert.equal(window.__TAURI_INTERNALS__.callbacks.size, 0);
    },
  };
}

test("an early invoke result waits for ordered channel events and ignores late text", async () => {
  const ipc = mockAgent("完整答案");
  const progress = [];
  const controller = new AbortController();
  const result = runAgent("qwen3.8-max", "你好", (event) => progress.push(event.type), controller.signal);
  await new Promise((resolve) => setImmediate(resolve));
  ipc.emit(0, "runStarted");
  ipc.emit(1, "roundStarted", { round: 1 });
  ipc.emit(3, "roundCompleted", { round: 1, toolCalls: 0 });
  ipc.emit(4, "runCompleted", { rounds: 1, toolCalls: 0 });
  ipc.emit(2, "textDelta", { round: 1, content: "完整" });
  ipc.emit(5, "textDelta", { round: 1, content: "迟到" });
  ipc.close(6);
  assert.equal(await result, "完整答案");
  assert.deepEqual(progress, ["runStarted", "roundStarted", "textDelta", "roundCompleted"]);
  controller.abort();
  assert.deepEqual(ipc.cancellations, []);
});

test("abort before registration cancels exactly once, even if completion races with stop", async () => {
  const ipc = mockAgent("迟到的回复");
  const controller = new AbortController();
  const result = runAgent("qwen3.8-flash", "测试", () => assert.fail("late event"), controller.signal);
  controller.abort();
  assert.deepEqual(ipc.cancellations, []);
  ipc.emit(0, "runStarted");
  assert.deepEqual(ipc.cancellations, [ipc.id]);
  ipc.emit(1, "roundStarted", { round: 1 });
  ipc.emit(2, "runCompleted", { rounds: 1, toolCalls: 0 });
  ipc.close(3);
  assert.equal(await result, null);
});

test("a session displays a committed answer when stop arrives too late, but discards cancelled output", async () => {
  for (const answer of ["已提交", null]) {
    const ipc = mockAgent(answer);
    const controller = new AbortController();
    const progress = [];
    const result = runAgent("qwen3.8-flash", "测试", (event) => progress.push(event.type), controller.signal, "session-1");
    ipc.emit(0, "runStarted");
    controller.abort();
    ipc.emit(1, "roundStarted", { round: 1 });
    ipc.emit(2, "textDelta", { round: 1, content: "已提交" });
    assert.deepEqual(progress, ["runStarted"]);
    ipc.emit(3, "runCompleted", { rounds: 1, toolCalls: 0 });
    ipc.close(4);
    assert.equal(await result, answer);
    assert.deepEqual(progress, answer ? ["runStarted", "roundStarted", "textDelta"] : ["runStarted"]);
  }
});

test("an already stopped task never invokes Rust, and IPC failures reject without a terminal event", async () => {
  let calls = 0;
  mockIPC(() => { calls++; throw new Error("配置错误"); });
  assert.equal(await runAgent("qwen3.8-flash", "测试", () => {}, AbortSignal.abort()), null);
  assert.equal(calls, 0);
  await assert.rejects(runAgent("qwen3.8-flash", "测试", () => {}), /配置错误/);
  assert.equal(calls, 1);
});

test("model failure waits for persistence and a failed write takes precedence", async () => {
  for (const saved of [true, false]) {
    const write = Promise.withResolvers();
    const ipc = mockAgent(write.promise);
    const result = runAgent("qwen3.8-max", "测试", () => {}, undefined, "session-1");
    let settled = false;
    const check = assert.rejects(result, saved ? /模型连接中断/ : /保存失败/).then(() => { settled = true; });
    ipc.emit(0, "runStarted");
    ipc.emit(1, "runFailed", { error: "streamInterrupted" });
    ipc.close(2);
    await new Promise((resolve) => setImmediate(resolve));
    assert.equal(settled, false);
    if (saved) write.resolve(null);
    else write.reject(new Error("保存失败"));
    await check;
  }
});
