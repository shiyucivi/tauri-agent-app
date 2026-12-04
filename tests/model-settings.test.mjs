import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import { MODEL_SELECTION_STORAGE_KEY, loadSelectedModelId, normalizeModelConfigInput, saveSelectedModelId } from "../src/utils/model-settings.ts";

const input = () => ({ name: "测试模型", model: "example-model", baseUrl: "https://api.example.com/v1", apiKey: "test-key" });
let values;
beforeEach(() => {
  values = new Map();
  globalThis.localStorage = {
    getItem(key) { return values.get(key) ?? null; },
    setItem(key, value) { values.set(key, value); },
  };
});

test("only the selected ID is persisted and it is scoped to the explicit user", () => {
  saveSelectedModelId("alice", "alice-model");
  saveSelectedModelId("bob", "bob-model");
  assert.equal(loadSelectedModelId("alice"), "alice-model");
  assert.equal(loadSelectedModelId("bob"), "bob-model");
  assert.equal(loadSelectedModelId("new-user"), "");
  assert.deepEqual([...values], [
    [`${MODEL_SELECTION_STORAGE_KEY}:user:alice`, "alice-model"],
    [`${MODEL_SELECTION_STORAGE_KEY}:user:bob`, "bob-model"],
  ]);
});

test("legacy local configuration is neither loaded nor overwritten", () => {
  const key = "tauri-agent-app:model-settings:v1:user:alice";
  const legacy = JSON.stringify({ models: [{ ...input(), id: "old" }], selectedModelId: "old" });
  values.set(key, legacy);
  assert.equal(loadSelectedModelId("alice"), "");
  saveSelectedModelId("alice", "cloud-model");
  assert.equal(values.get(key), legacy);
});

test("normalizes input and allows local services without an API key", () => {
  assert.deepEqual(normalizeModelConfigInput({ ...input(), name: " 本地模型 ", model: " local-model ", baseUrl: " http://localhost:11434/v1/// ", apiKey: "" }), {
    name: "本地模型", model: "local-model", baseUrl: "http://localhost:11434/v1", apiKey: "",
  });
});

test("rejects invalid fields, unsafe URLs and server field limits", () => {
  for (const baseUrl of ["bad-url", "javascript:alert(1)", "ftp://example.com", "https://user:pass@example.com", "https://example.com?key=1", "https://example.com/#fragment", `https://example.com/${"a".repeat(2048)}`]) {
    assert.throws(() => normalizeModelConfigInput({ ...input(), baseUrl }));
  }
  for (const value of [null, {}, { ...input(), name: " " }, { ...input(), name: "字".repeat(101) }, { ...input(), name: "bad\0name" },
    { ...input(), model: "m".repeat(256) }, { ...input(), apiKey: 123 }, { ...input(), apiKey: "密钥" },
    { ...input(), apiKey: "key\ninjected" }, { ...input(), apiKey: "k".repeat(4097) }]) {
    assert.throws(() => normalizeModelConfigInput(value));
  }
  assert.equal(normalizeModelConfigInput({ ...input(), name: "😀".repeat(100) }).name.length, 200);
});

test("storage failures are reported without changing existing selection", () => {
  saveSelectedModelId("alice", "first");
  localStorage.setItem = () => { throw new Error("QuotaExceededError"); };
  assert.throws(() => saveSelectedModelId("alice", "second"));
  assert.equal(loadSelectedModelId("alice"), "first");
});
