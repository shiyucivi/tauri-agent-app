import assert from "node:assert/strict";
import { test } from "node:test";
import { AuthClient } from "../src/api/auth.ts";

const user = { id: "user-one", email: "user@example.test", display_name: "Test", created_at: "2026-11-29T00:00:00Z" };
const session = (token = "access-one") => ({ access_token: token, refresh_token: "refresh-one", token_type: "bearer", expires_in: 3600, user });
const json = (value, status = 200) => new Response(JSON.stringify(value), { status, headers: { "Content-Type": "application/json" } });

test("login keeps tokens out of storage and sends passwords without trimming", async () => {
  let changed;
  const client = new AuthClient("http://127.0.0.1:3000", value => { changed = value; }, async (url, init) => {
    assert.equal(url, "http://127.0.0.1:3000/api/auth/login");
    assert.deepEqual(JSON.parse(init.body), { email: "user@example.test", password: " password with spaces " });
    assert.equal(init.credentials, "omit");
    assert.equal(init.cache, "no-store");
    return json(session());
  });
  globalThis.localStorage = { setItem() { assert.fail("must not persist session"); } };
  globalThis.sessionStorage = globalThis.localStorage;
  try { await client.login(" user@example.test ", " password with spaces "); assert.deepEqual(changed, user); }
  finally { client.dispose(); }
});

test("rejected or malformed logins never authenticate the UI", async () => {
  for (const response of [json({ message: "邮箱或密码不正确。" }, 401), json({ ...session(), access_token: "" })]) {
    let authenticated = false;
    const client = new AuthClient("https://api.example.test", () => { authenticated = true; }, async () => response);
    try { await assert.rejects(client.login(user.email, "wrong")); assert.equal(authenticated, false); }
    finally { client.dispose(); }
  }
});

test("concurrent refreshes share one rotating refresh token request", async () => {
  let refreshCalls = 0;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  const client = new AuthClient("http://localhost:3000", () => {}, async (url) => {
    if (url.endsWith("/refresh")) { ++refreshCalls; await gate; return json(session("access-two")); }
    return json(session());
  });
  try {
    await client.login(user.email, "password");
    const first = client.refresh(); const second = client.refresh();
    assert.equal(first, second);
    release(); await Promise.all([first, second]);
    assert.equal(refreshCalls, 1);
  } finally { client.dispose(); }
});

test("logout clears local state even when remote revocation fails", async () => {
  let changed;
  const client = new AuthClient("http://localhost:3000", value => { changed = value; }, async url => {
    if (url.endsWith("/logout")) throw new Error("network unavailable");
    return json(session());
  });
  try {
    await client.login(user.email, "password");
    await assert.rejects(client.logout());
    assert.equal(changed, null);
    await assert.rejects(client.getUser(), /请先登录/);
  } finally { client.dispose(); }
});

test("late refresh responses cannot restore a signed-out session", async () => {
  let changed;
  let release;
  const gate = new Promise(resolve => { release = resolve; });
  const client = new AuthClient("http://localhost:3000", value => { changed = value; }, async url => {
    if (url.endsWith("/refresh")) { await gate; return json(session("late-token")); }
    if (url.endsWith("/logout")) return new Response(null, { status: 204 });
    return json(session());
  });
  try {
    await client.login(user.email, "password");
    const pending = client.refresh(); await client.logout();
    release(); await pending;
    assert.equal(changed, null);
  } finally { client.dispose(); }
});

test("protected requests refresh once after expiry and retry with the new token", async () => {
  const tokens = [];
  const client = new AuthClient("http://localhost:3000", () => {}, async (url, init) => {
    if (url.endsWith("/me")) {
      tokens.push(init.headers.Authorization);
      return tokens.length === 1 ? json({}, 401) : json(user);
    }
    return json(session(url.endsWith("/refresh") ? "access-two" : "access-one"));
  });
  try {
    await client.login(user.email, "password");
    assert.deepEqual(await client.getUser(), user);
    assert.deepEqual(tokens, ["Bearer access-one", "Bearer access-two"]);
  } finally { client.dispose(); }
});

test("remote HTTP endpoints and credential-bearing URLs are rejected", () => {
  for (const url of ["http://remote.example.test", "https://name:secret@example.test", "https://example.test/path", "https://example.test?key=value"]) {
    assert.throws(() => new AuthClient(url, () => {}));
  }
});
