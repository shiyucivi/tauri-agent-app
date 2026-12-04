import { test, expect, type Page } from "@playwright/test";

const user = { id: "browser-test-user", email: "browser@example.test", display_name: "测试用户", created_at: "2026-11-29T00:00:00Z" };
type SavedModel = { id: string; name: string; model: string; baseUrl: string; apiKey: string; hasApiKey: boolean; createdAt: string; updatedAt: string; ownerId: string };

function summary(row: SavedModel) {
  return { id: row.id, name: row.name, model: row.model, baseUrl: row.baseUrl,
    hasApiKey: row.hasApiKey, createdAt: row.createdAt, updatedAt: row.updatedAt };
}

async function mockServer(page: Page) {
  const state = { user: { ...user }, rows: new Map<string, SavedModel>(), writesFail: false,
    listFailures: 0, patches: [] as Record<string, string>[], details: [] as string[],
    writeGate: null as Promise<void> | null, sessionExpired: false };
  let sequence = 0;
  const headers = { "access-control-allow-origin": "http://127.0.0.1:1420",
    "access-control-allow-methods": "GET, POST, PATCH, DELETE, OPTIONS", "access-control-allow-headers": "content-type, authorization" };
  await page.route("http://127.0.0.1:3000/api/**", async route => {
    const request = route.request();
    const method = request.method();
    if (method === "OPTIONS") return route.fulfill({ status: 204, headers });
    const path = new URL(request.url()).pathname;
    if (path.endsWith("/logout")) return route.fulfill({ status: 204, headers });
    if (path.endsWith("/login") || path.endsWith("/refresh")) {
      if (path.endsWith("/refresh") && state.sessionExpired) {
        return route.fulfill({ status: 401, headers, json: { message: "登录已失效。" } });
      }
      if (path.endsWith("/login") && request.postDataJSON().password !== "correct-password") {
        return route.fulfill({ status: 401, headers, json: { message: "邮箱或密码不正确。" } });
      }
      return route.fulfill({ headers, json: { access_token: "browser-access-token", refresh_token: "browser-refresh-token", token_type: "bearer", expires_in: 3600, user: state.user } });
    }
    expect(request.headers().authorization).toBe("Bearer browser-access-token");
    if (["POST", "PATCH", "DELETE"].includes(method) && state.writeGate) await state.writeGate;
    if (state.sessionExpired) return route.fulfill({ status: 401, headers, json: { message: "登录已失效。" } });
    if (path.endsWith("/me")) return route.fulfill({ headers, json: state.user });
    if (path === "/api/model-configs" && method === "GET") {
      if (state.listFailures-- > 0) return route.fulfill({ status: 502, headers, json: { message: "模型配置加载失败。" } });
      return route.fulfill({ headers, json: [...state.rows.values()].filter(row => row.ownerId === state.user.id).map(summary) });
    }
    if (state.writesFail && ["POST", "PATCH", "DELETE"].includes(method)) {
      return route.fulfill({ status: 502, headers, json: { message: "保存服务暂时不可用。" } });
    }
    if (path === "/api/model-configs" && method === "POST") {
      const input = request.postDataJSON();
      expect(input.id).toBeUndefined();
      expect(input.userId).toBeUndefined();
      const id = `00000000-0000-4000-8000-${String(++sequence).padStart(12, "0")}`;
      const row: SavedModel = { ...input, id, ownerId: state.user.id, hasApiKey: !!input.apiKey,
        createdAt: "2026-12-03T00:00:00Z", updatedAt: "2026-12-03T00:00:00Z" };
      state.rows.set(id, row);
      return route.fulfill({ status: 201, headers, json: summary(row) });
    }
    const id = path.split("/").at(-1)!;
    const row = state.rows.get(id);
    if (!row || row.ownerId !== state.user.id) return route.fulfill({ status: 404, headers, json: { message: "模型配置不存在。" } });
    if (method === "GET") {
      state.details.push(id);
      return route.fulfill({ headers, json: { ...summary(row), apiKey: row.apiKey } });
    }
    if (method === "PATCH") {
      const input = request.postDataJSON();
      state.patches.push(input);
      Object.assign(row, input, { updatedAt: "2026-12-03T00:01:00Z" });
      row.hasApiKey = !!row.apiKey;
      return route.fulfill({ headers, json: summary(row) });
    }
    expect(method).toBe("DELETE");
    state.rows.delete(id);
    return route.fulfill({ status: 204, headers });
  });
  return state;
}

async function signIn(page: Page, email = user.email, destination: "chat" | "settings" = "chat") {
  await page.getByRole("textbox", { name: "邮箱" }).fill(email);
  await page.locator("#login-password").fill("correct-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByRole("heading", { name: destination === "chat" ? "AI Agent" : "模型配置", exact: true })).toBeVisible();
  await expect(page.getByText("正在加载模型配置…", { exact: true })).toHaveCount(0);
}

async function openSettings(page: Page) {
  await page.getByRole("button", { name: "用户设置" }).click();
  await page.getByRole("menuitem", { name: "设置", exact: true }).click();
  await expect(page.getByRole("heading", { name: "模型配置", exact: true })).toBeVisible();
  await expect(page).toHaveURL(/#\/settings$/);
}

async function signOut(page: Page) {
  await page.getByRole("button", { name: "用户设置" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect(page).toHaveURL(/#\/login(?:\?|$)/);
}

test("login, cloud settings and logout keep only the user's selected model on the device", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  const state = await mockServer(page);
  await page.goto("/");
  await expect(page.getByRole("button", { name: "登录", exact: true })).toBeDisabled();
  await page.getByRole("textbox", { name: "邮箱" }).fill(user.email);
  await page.locator("#login-password").fill("wrong-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("邮箱或密码不正确。");
  await expect(page.locator("#login-password")).toHaveValue("");
  await page.getByRole("button", { name: "显示密码" }).click();
  await expect(page.locator("#login-password")).toHaveAttribute("type", "text");
  await signIn(page);
  await page.getByRole("textbox", { name: "消息", exact: true }).fill("保留这条草稿");
  await openSettings(page);
  await expect(page.getByRole("button", { name: "新增模型", exact: true })).toBeEnabled();
  await page.getByRole("button", { name: "新增模型", exact: true }).click();
  await page.getByRole("textbox", { name: "配置名称" }).fill("测试模型");
  await page.getByRole("textbox", { name: "模型 ID" }).fill("test-model");
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "测试模型", exact: true })).toBeVisible();
  await page.getByRole("link", { name: "返回对话" }).click();
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("保留这条草稿");
  await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("测试模型");
  await signOut(page);
  await signIn(page);
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("");
  await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("测试模型");
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  for (const secret of ["browser-access-token", "browser-refresh-token", "correct-password", "test-model", "baseUrl", "apiKey"]) expect(stored).not.toContain(secret);
  expect(state.details).toEqual([]);
  await signOut(page);
  state.user = { ...user, id: "second-user", email: "second@example.test" };
  await signIn(page, state.user.email);
  await expect(page.getByRole("combobox", { name: "选择模型" })).toBeDisabled();
  expect(errors).toEqual([]);
});

test("cloud CRUD preserves or clears keys explicitly and chat fetches detail before Tauri invocation", async ({ page }) => {
  const state = await mockServer(page);
  await page.addInitScript(() => {
    const callbacks = new Map<number, (value: unknown) => void>();
    let sequence = 0;
    const scope = window as unknown as { __TAURI_INTERNALS__: unknown; __chatConfig: Record<string, string> };
    scope.__TAURI_INTERNALS__ = {
      transformCallback(callback: (value: unknown) => void) { const id = ++sequence; callbacks.set(id, callback); return id; },
      unregisterCallback(id: number) { callbacks.delete(id); },
      async invoke(command: string, args: { config: Record<string, string>; onEvent: { id: number } }) {
        if (command !== "chat_stream") throw new Error("unexpected command");
        scope.__chatConfig = args.config;
        const callback = callbacks.get(args.onEvent.id)!;
        callback({ index: 0, message: { type: "delta", content: "模拟模型回复" } });
        callback({ index: 1, message: { type: "done" } });
        callback({ index: 2, end: true });
      },
    };
  });
  await page.goto("/");
  await signIn(page);
  await openSettings(page);
  await page.getByRole("button", { name: "新增模型", exact: true }).click();
  await page.getByRole("textbox", { name: "配置名称" }).fill("云端模型");
  await page.getByRole("textbox", { name: "模型 ID" }).fill("cloud-model");
  await page.getByLabel("API Key", { exact: true }).fill("initial-fake-key");
  state.writesFail = true;
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("dialog").getByRole("alert")).toHaveText("保存服务暂时不可用。");
  await expect(page.getByRole("textbox", { name: "配置名称" })).toHaveValue("云端模型");
  expect(state.rows.size).toBe(0);
  state.writesFail = false;
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "云端模型", exact: true })).toBeVisible();
  const first = [...state.rows.keys()][0];
  await page.getByRole("button", { name: "编辑 云端模型", exact: true }).click();
  await expect(page.getByLabel("API Key", { exact: true })).toHaveValue("");
  await page.getByRole("textbox", { name: "配置名称" }).fill("修改名称");
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "修改名称", exact: true })).toBeVisible();
  expect(state.patches[0]).not.toHaveProperty("apiKey");
  expect(state.rows.get(first)!.apiKey).toBe("initial-fake-key");
  await page.getByRole("button", { name: "编辑 修改名称", exact: true }).click();
  await page.getByRole("checkbox", { name: "清除已保存的 API Key" }).check();
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  expect(state.rows.get(first)!.apiKey).toBe("");
  await page.getByRole("button", { name: "编辑 修改名称", exact: true }).click();
  await page.getByLabel("API Key", { exact: true }).fill("replacement-fake-key");
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("dialog")).toBeHidden();
  await page.getByRole("button", { name: "新增模型", exact: true }).click();
  await page.getByRole("textbox", { name: "配置名称" }).fill("备用模型");
  await page.getByRole("textbox", { name: "模型 ID" }).fill("backup-model");
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "备用模型", exact: true })).toBeVisible();
  await expect(page.locator("body")).not.toHaveCSS("pointer-events", "none");
  expect(state.details).toEqual([]);
  await page.getByRole("link", { name: "返回对话" }).click();
  await page.getByRole("textbox", { name: "消息", exact: true }).fill("你好");
  await page.getByRole("button", { name: "发送", exact: true }).click();
  await expect(page.getByRole("log")).toContainText("模拟模型回复");
  expect(state.details).toEqual([first]);
  expect(await page.evaluate(() => (window as unknown as { __chatConfig: Record<string, string> }).__chatConfig.apiKey)).toBe("replacement-fake-key");
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  expect(stored).not.toContain("fake-key");
  await openSettings(page);
  state.writesFail = true;
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "删除 修改名称", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("保存服务暂时不可用。");
  await expect(page.getByRole("heading", { name: "修改名称", exact: true })).toBeVisible();
  state.writesFail = false;
  page.once("dialog", dialog => dialog.accept());
  await page.getByRole("button", { name: "删除 修改名称", exact: true }).click();
  await expect(page.getByRole("heading", { name: "修改名称", exact: true })).toHaveCount(0);
  await page.getByRole("link", { name: "返回对话" }).click();
  await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("备用模型");
  await expect(page.getByRole("log")).toContainText("模拟模型回复");
  await signOut(page);
  await signIn(page);
  await expect(page.getByRole("log")).toHaveText("");
});

test("protected deep links return to settings after login and require login again after reload", async ({ page }) => {
  await mockServer(page);
  await page.goto("/#/settings");
  await expect(page).toHaveURL(/#\/login\?redirect=/);
  await expect(page.getByRole("heading", { name: "模型配置", exact: true })).toHaveCount(0);
  await signIn(page, user.email, "settings");
  await expect(page).toHaveURL(/#\/settings$/);
  await page.reload();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect(page).toHaveURL(/#\/login\?redirect=/);
  await signIn(page, user.email, "settings");
  await page.getByRole("link", { name: "返回对话" }).click();
  await expect(page).toHaveURL(/#\/$/);
});

test("browser back and forward preserve chat drafts and authenticated routes reject the login page", async ({ page }) => {
  await mockServer(page);
  await page.goto("/");
  await signIn(page);
  await page.getByRole("textbox", { name: "消息", exact: true }).fill("通过路由保留草稿");
  await openSettings(page);
  await page.goBack();
  await expect(page).toHaveURL(/#\/$/);
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("通过路由保留草稿");
  await page.goForward();
  await expect(page).toHaveURL(/#\/settings$/);
  await expect(page.getByRole("heading", { name: "模型配置", exact: true })).toBeVisible();
  await page.getByRole("link", { name: "返回对话" }).click();
  await page.evaluate(() => { window.location.hash = "/login"; });
  await expect(page).toHaveURL(/#\/$/);
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("通过路由保留草稿");
  await page.evaluate(() => { window.location.hash = "/unknown-page"; });
  await expect(page).toHaveURL(/#\/$/);
});

test("a pending configuration write blocks browser back until it finishes", async ({ page }) => {
  const state = await mockServer(page);
  let release!: () => void;
  state.writeGate = new Promise<void>(resolve => { release = resolve; });
  try {
    await page.goto("/");
    await signIn(page);
    await openSettings(page);
    await page.getByRole("button", { name: "新增模型", exact: true }).click();
    await page.getByRole("textbox", { name: "配置名称" }).fill("等待保存");
    await page.getByRole("textbox", { name: "模型 ID" }).fill("pending-model");
    await page.getByRole("button", { name: "保存配置" }).click();
    await expect(page.getByRole("link", { name: "返回对话", includeHidden: true })).toBeDisabled();
    await page.goBack();
    await expect(page).toHaveURL(/#\/settings$/);
    release();
    await expect(page.getByRole("dialog")).toBeHidden();
    await page.getByRole("link", { name: "返回对话" }).click();
    await expect(page).toHaveURL(/#\/$/);
    await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("等待保存");
  } finally { release(); }
});

test("session expiry during a configuration write can still leave settings for login", async ({ page }) => {
  const state = await mockServer(page);
  await page.goto("/");
  await signIn(page);
  await openSettings(page);
  await page.getByRole("button", { name: "新增模型", exact: true }).click();
  await page.getByRole("textbox", { name: "配置名称" }).fill("过期会话");
  await page.getByRole("textbox", { name: "模型 ID" }).fill("expired-model");
  state.sessionExpired = true;
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect(page).toHaveURL(/#\/login(?:\?|$)/);
  await expect(page.getByRole("dialog")).toHaveCount(0);
});

test("login redirect parameters cannot navigate to an external URL", async ({ page }) => {
  await mockServer(page);
  await page.goto("/#/login?redirect=https%3A%2F%2Fexample.invalid");
  await signIn(page);
  await expect(page).toHaveURL(/#\/$/);
});

test("a failed cloud list can be retried without replacing it with local credentials", async ({ page }) => {
  const state = await mockServer(page);
  state.listFailures = 1;
  await page.goto("/");
  await signIn(page);
  await expect(page.getByRole("alert")).toHaveText("模型配置加载失败。");
  await page.getByRole("button", { name: "重试", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveCount(0);
  await openSettings(page);
  await expect(page.getByText("尚未配置模型 API", { exact: true })).toBeVisible();
});

test("login page fits the viewport and restores a logged-out state after reload", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
  await page.reload();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
});
