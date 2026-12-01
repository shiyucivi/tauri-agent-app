import assert from "node:assert/strict";
import { beforeEach, test } from "node:test";
import {
  MODEL_STORAGE_KEY,
  loadModelSettings,
  normalizeModelConfig,
  saveModelSettings,
  setModelSettingsUser,
} from "../src/utils/model-settings.ts";

let cached = null;
const model = (id = "first") => ({
  id, name: "测试模型", model: "example-model",
  baseUrl: "https://api.example.com/v1", apiKey: "test-key-not-real",
});

beforeEach(() => {
  setModelSettingsUser(null);
  cached = null;
  globalThis.localStorage = {
    getItem(key) { assert.equal(key, MODEL_STORAGE_KEY); return cached; },
    setItem(key, value) { assert.equal(key, MODEL_STORAGE_KEY); cached = value; },
  };
});

test("model API keys and selection are isolated between signed-in users", () => {
  const values = new Map();
  globalThis.localStorage = {
    getItem(key) { return values.get(key) ?? null; },
    setItem(key, value) { values.set(key, value); },
  };
  setModelSettingsUser("alice");
  const aliceSettings = { models: [model("alice-model")], selectedModelId: "alice-model" };
  saveModelSettings(aliceSettings);
  setModelSettingsUser("bob");
  assert.deepEqual(loadModelSettings(), { models: [], selectedModelId: "" });
  saveModelSettings({ models: [model("bob-model")], selectedModelId: "bob-model" });
  setModelSettingsUser("alice");
  assert.deepEqual(loadModelSettings(), aliceSettings);
  setModelSettingsUser(null);
  assert.deepEqual(loadModelSettings(), { models: [], selectedModelId: "" });
});

test("an empty cache starts without models", () => {
  assert.deepEqual(loadModelSettings(), { models: [], selectedModelId: "" });
});

test("normalizes fields and permits local servers without an API key", () => {
  assert.deepEqual(normalizeModelConfig({
    ...model(), name: " 本地模型 ", model: " local-model ",
    baseUrl: " http://localhost:11434/v1/// ", apiKey: "",
  }), {
    ...model(), name: "本地模型", model: "local-model",
    baseUrl: "http://localhost:11434/v1", apiKey: "",
  });
});

test("rejects invalid URLs and incomplete model configurations", () => {
  for (const baseUrl of ["bad-url", "javascript:alert(1)", "ftp://example.com", "https://user:pass@example.com", "https://example.com/v1?key=1", "https://example.com/#fragment"]) {
    assert.throws(() => normalizeModelConfig({ ...model(), baseUrl }));
  }
  for (const value of [null, {}, { ...model(), name: " " }, { ...model(), model: "" }, { ...model(), apiKey: 123 }]) {
    assert.throws(() => normalizeModelConfig(value));
  }
});

test("restores all model fields and the selected model", () => {
  const settings = { models: [model(), model("second")], selectedModelId: "second" };
  saveModelSettings(settings);
  assert.deepEqual(loadModelSettings(), settings);
});

test("falls back to an existing model when the selected one is deleted", () => {
  const saved = saveModelSettings({ models: [model("second")], selectedModelId: "first" });
  assert.equal(saved.selectedModelId, "second");
  assert.equal(loadModelSettings().selectedModelId, "second");
  assert.deepEqual(saveModelSettings({ models: [], selectedModelId: "second" }), { models: [], selectedModelId: "" });
});

test("malformed cache is reported without silently overwriting it", () => {
  for (const value of ["{invalid", "null", JSON.stringify({ models: [{}], selectedModelId: "" }), JSON.stringify({ models: [], selectedModelId: 123 })]) {
    cached = value;
    assert.throws(loadModelSettings);
    assert.equal(cached, value);
  }
});

test("rejects duplicate model identifiers before writing", () => {
  assert.throws(() => saveModelSettings({ models: [model(), model()], selectedModelId: "first" }));
  assert.equal(cached, null);
});

test("storage failures preserve the previous cache and are reported to callers", () => {
  const settings = { models: [model()], selectedModelId: "first" };
  saveModelSettings(settings);
  const previous = cached;
  localStorage.setItem = () => { throw new Error("QuotaExceededError"); };
  assert.throws(() => saveModelSettings({ models: [], selectedModelId: "" }));
  assert.equal(cached, previous);
  assert.deepEqual(loadModelSettings(), settings);
});
