import assert from "node:assert/strict";
import { test } from "node:test";
import { ModelConfigsClient } from "../src/api/model-configs.ts";

const input = { name: "云端模型", model: "test-model", baseUrl: "https://api.example.test/v1", apiKey: "test-key" };
const summary = { id: "model-one", name: input.name, model: input.model, baseUrl: input.baseUrl, hasApiKey: true, createdAt: "2026-12-03T00:00:00Z", updatedAt: "2026-12-03T00:00:00Z" };

test("list keeps only summaries and detail returns a validated key without persistence", async () => {
  const requests = [];
  globalThis.localStorage = { setItem() { assert.fail("model credentials must not be persisted"); } };
  const client = new ModelConfigsClient({ authenticatedRequest: async path => {
    requests.push(path);
    return path.endsWith("model-one") ? { ...summary, apiKey: input.apiKey } : [{ ...summary, apiKey: "unexpected-secret" }];
  } });
  assert.deepEqual(await client.list(), [summary]);
  assert.deepEqual(await client.get("model-one"), { id: "model-one", ...input });
  assert.deepEqual(requests, ["/api/model-configs", "/api/model-configs/model-one"]);
});

test("create, patch and delete use the API contract and distinguish omitted and empty keys", async () => {
  const requests = [];
  const client = new ModelConfigsClient({ authenticatedRequest: async (path, init) => {
    requests.push({ path, method: init.method, body: init.body && JSON.parse(init.body) });
    return init.method === "DELETE" ? undefined : summary;
  } });
  await client.create(input);
  await client.update(summary.id, { name: "new name" });
  await client.update(summary.id, { apiKey: "" });
  await client.remove(summary.id);
  assert.deepEqual(requests, [
    { path: "/api/model-configs", method: "POST", body: input },
    { path: "/api/model-configs/model-one", method: "PATCH", body: { name: "new name" } },
    { path: "/api/model-configs/model-one", method: "PATCH", body: { apiKey: "" } },
    { path: "/api/model-configs/model-one", method: "DELETE", body: undefined },
  ]);
});

test("malformed, duplicate and unrelated responses are rejected without exposing secrets", async () => {
  for (const value of [null, {}, [summary, summary], [{ ...summary, hasApiKey: "yes" }], [{ ...summary, baseUrl: "ftp://example.test" }]]) {
    const client = new ModelConfigsClient({ authenticatedRequest: async () => value });
    await assert.rejects(client.list());
  }
  for (const value of [{ ...summary, id: "other", apiKey: input.apiKey }, { ...summary, apiKey: null }, { ...summary, apiKey: "invalid\nsecret" }]) {
    const client = new ModelConfigsClient({ authenticatedRequest: async () => value });
    await assert.rejects(client.get(summary.id), error => !error.message.includes("secret") && !error.message.includes(input.apiKey));
  }
  const client = new ModelConfigsClient({ authenticatedRequest: async () => ({ ...summary, id: "other" }) });
  await assert.rejects(client.update(summary.id, { name: "new" }), /错误的配置/);
});

test("request failures propagate to the caller and identifiers cannot escape the URL path", async () => {
  const failure = new Error("配置不存在。");
  const client = new ModelConfigsClient({ authenticatedRequest: async path => {
    assert.equal(path, "/api/model-configs/one%2Ftwo%3Fsecret");
    throw failure;
  } });
  await assert.rejects(client.get("one/two?secret"), error => error === failure);
});
