import assert from "node:assert/strict";
import { webcrypto } from "node:crypto";
import { afterEach, beforeEach, test } from "node:test";
import { clearMocks, mockIPC } from "@tauri-apps/api/mocks";
import { streamChat } from "../src/api/chat-stream.ts";
import { SYSTEM_PROMPT } from "../src/constants/system-prompt.ts";

const config = { baseUrl: "https://api.example.com/v1", model: "test-model", apiKey: "test-key" };

beforeEach(() => { globalThis.window = { crypto: webcrypto }; });
afterEach(() => { clearMocks(); delete globalThis.window; });

function send(channel, index, message) {
  window.__TAURI_INTERNALS__.runCallback(channel.id, { index, message });
}

function close(channel, index) {
  window.__TAURI_INTERNALS__.runCallback(channel.id, { index, end: true });
}

test("delivers fragments in channel order and finishes after all fragments", async () => {
  let channel;
  mockIPC((command, args) => {
    assert.equal(command, "chat_stream");
    assert.deepEqual(args.config, { ...config, systemPrompt: SYSTEM_PROMPT });
    assert.equal(args.message, "你好");
    channel = args.onEvent;
  });
  const chunks = [];
  const result = streamChat(config, "你好", (chunk) => chunks.push(chunk));
  send(channel, 1, { type: "delta", content: "好" });
  assert.deepEqual(chunks, []);
  send(channel, 0, { type: "delta", content: "你" });
  assert.deepEqual(chunks, ["你", "好"]);
  send(channel, 2, { type: "done" });
  close(channel, 3);
  await result;
  assert.equal(window.__TAURI_INTERNALS__.callbacks.size, 0);
});

test("waits for channel completion even if invoke resolves first", async () => {
  let channel;
  mockIPC((_, args) => { channel = args.onEvent; });
  let finished = false;
  let text = "";
  const result = streamChat(config, "你好", (chunk) => { text += chunk; })
    .then(() => { finished = true; });
  await Promise.resolve();
  await Promise.resolve();
  assert.equal(finished, false);
  send(channel, 0, { type: "delta", content: "回复" });
  assert.equal(text, "回复");
  send(channel, 1, { type: "done" });
  close(channel, 2);
  await result;
  assert.equal(finished, true);
});

test("reports a stream error while preserving received fragments and ignoring later messages", async () => {
  let channel;
  mockIPC((_, args) => { channel = args.onEvent; });
  const chunks = [];
  const result = streamChat(config, "你好", (chunk) => chunks.push(chunk));
  const rejected = assert.rejects(result, (error) => error === "连接中断");
  send(channel, 0, { type: "delta", content: "部分回复" });
  send(channel, 1, { type: "error", message: "连接中断" });
  send(channel, 2, { type: "delta", content: "迟到的内容" });
  close(channel, 3);
  await rejected;
  assert.deepEqual(chunks, ["部分回复"]);
});

test("reports transport failures without waiting for a channel event", async () => {
  mockIPC(() => { throw "command unavailable"; });
  await assert.rejects(streamChat(config, "你好", () => {}), (error) => error === "command unavailable");
});
