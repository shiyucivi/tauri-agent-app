import { test, expect, type Page } from "@playwright/test";

const user = { id: "browser-test-user", email: "browser@example.test", display_name: "测试用户", created_at: "2026-11-29T00:00:00Z" };

async function mockServer(page: Page) {
  const requests: string[] = [];
  const headers = {
    "access-control-allow-origin": "http://127.0.0.1:1420",
    "access-control-allow-methods": "GET, POST, OPTIONS",
    "access-control-allow-headers": "content-type, authorization",
  };
  await page.route("http://127.0.0.1:3000/api/**", async route => {
    const request = route.request();
    if (request.method() === "OPTIONS") return route.fulfill({ status: 204, headers });
    const path = new URL(request.url()).pathname;
    requests.push(path);
    if (path === "/api/auth/logout") {
      expect(request.headers().authorization).toBe("Bearer browser-access-token");
      return route.fulfill({ status: 204, headers });
    }
    if (path === "/api/auth/login") {
      if (request.postDataJSON().password !== "correct-password") {
        return route.fulfill({ status: 401, headers, json: { message: "邮箱或密码不正确。" } });
      }
      return route.fulfill({ headers, json: {
        access_token: "browser-access-token", refresh_token: "browser-refresh-token",
        token_type: "bearer", expires_in: 3600, user,
      } });
    }
    return route.fulfill({ status: 404, headers });
  });
  return requests;
}

async function signIn(page: Page, password = "correct-password") {
  await page.getByRole("textbox", { name: "邮箱" }).fill(user.email);
  await page.locator("#login-password").fill(password);
  await page.getByRole("button", { name: "登录", exact: true }).click();
}

test("login and logout show the account without loading model settings", async ({ page }) => {
  const requests = await mockServer(page);
  await page.goto("/");
  await signIn(page, "bad-password");
  await expect(page.getByRole("alert")).toHaveText("邮箱或密码不正确。");
  await expect(page.locator("#login-password")).toHaveValue("");
  await signIn(page);
  await expect(page.getByRole("heading", { name: "AI Agent" })).toBeVisible();
  const userMenu = page.getByRole("button", { name: "用户菜单" });
  await expect(userMenu).toHaveText("测试用户");
  await expect(page.getByRole("combobox", { name: "选择模型" })).toHaveText("qwen3.8-flash");
  await userMenu.click();
  await expect(page.getByRole("menuitem", { name: "设置", exact: true })).toHaveCount(0);
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect.poll(() => requests).toEqual(["/api/auth/login", "/api/auth/login", "/api/auth/logout"]);
  expect(await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }))).not.toContain("browser-access-token");
});

test("legacy settings links reach the protected chat and reload requires login", async ({ page }) => {
  await mockServer(page);
  await page.goto("/#/settings");
  await expect(page).toHaveURL(/#\/login$/);
  await signIn(page);
  await expect(page).toHaveURL(/#\/$/);
  await page.evaluate(() => { window.location.hash = "/settings"; });
  await expect(page).toHaveURL(/#\/$/);
  await expect(page.getByRole("heading", { name: "AI Agent" })).toBeVisible();
  await page.reload();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
});

async function mockTauriResponses(page: Page) {
  await page.addInitScript(() => {
    const callbacks = new Map<number, (value: unknown) => void>();
    const pending = new Map<number, number>();
    let sequence = 0;
    const scope = window as unknown as { __TAURI_INTERNALS__: unknown; responseInvocations: unknown[] };
    scope.responseInvocations = [];
    scope.__TAURI_INTERNALS__ = {
      transformCallback(callback: (value: unknown) => void) {
        const id = ++sequence;
        callbacks.set(id, callback);
        return id;
      },
      unregisterCallback(id: number) { callbacks.delete(id); },
      async invoke(command: string, args: { model: string; message: string; onEvent: { id: number }; channelId: number }) {
        if (command === "cancel_response_stream") {
          const index = pending.get(args.channelId);
          const callback = callbacks.get(args.channelId);
          if (index === undefined || !callback) throw new Error("Invalid cancellation channel");
          pending.delete(args.channelId);
          callback({ index, message: { type: "delta", content: "迟到的分片" } });
          callback({ index: index + 1, message: { type: "cancelled" } });
          callback({ index: index + 2, end: true });
          return;
        }
        scope.responseInvocations.push({
          command, keys: Object.keys(args).sort(), model: args.model, message: args.message,
        });
        const callback = callbacks.get(args.onEvent.id)!;
        callback({ index: 0, message: { type: "started" } });
        if (args.message === "等待首片") {
          pending.set(args.onEvent.id, 1);
          return;
        }
        callback({ index: 1, message: { type: "delta", content: "模拟回复" } });
        if (args.message === "已收到分片") {
          pending.set(args.onEvent.id, 2);
          return;
        }
        callback({ index: 2, message: args.message === "会失败"
          ? { type: "error", message: "模型连接中断" }
          : { type: "done" } });
        callback({ index: 3, end: true });
      },
    };
  });
}

test("chat sends the selected model to Tauri and preserves partial replies", async ({ page }) => {
  const requests = await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const send = page.getByRole("button", { name: "发送", exact: true });
  const selector = page.getByRole("combobox", { name: "选择模型" });
  await expect(selector).toHaveText("qwen3.8-flash");
  await input.fill(" 你好 ");
  await send.click();
  await expect(page.getByRole("log")).toContainText("模拟回复");
  await selector.click();
  await expect(page.getByRole("option")).toHaveCount(2);
  await page.getByRole("option", { name: "qwen3.8-max" }).click();
  await expect(selector).toHaveText("qwen3.8-max");
  await input.fill("会失败");
  await send.click();
  await expect(page.getByRole("alert")).toHaveText("模型连接中断");
  await expect(page.locator('[data-role="assistant"] p')).toHaveText(["模拟回复", "模拟回复"]);
  expect(await page.evaluate(() => (window as unknown as { responseInvocations: unknown[] }).responseInvocations)).toEqual([
    { command: "response_stream", keys: ["message", "model", "onEvent"], model: "qwen3.8-flash", message: "你好" },
    { command: "response_stream", keys: ["message", "model", "onEvent"], model: "qwen3.8-max", message: "会失败" },
  ]);
  expect(requests).toEqual(["/api/auth/login"]);
});

test("the send button stops generation and can send again", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);

  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const button = page.locator("#send-button");
  const replies = page.locator('[data-role="assistant"]');

  await input.fill("等待首片");
  await button.click();
  await expect(button).toHaveText("停止");
  await expect(replies.nth(0).locator("p")).toHaveText(["正在思考…"]);
  await button.click();
  await expect(button).toHaveText("发送");
  await expect(replies.nth(0).locator("p")).toHaveText(["已停止输出"]);

  await input.fill("已收到分片");
  await button.click();
  await expect(button).toHaveText("停止");
  await expect(replies.nth(0).locator("p")).toHaveText(["已停止输出"]);
  await expect(replies.nth(1).locator("p")).toHaveText(["模拟回复"]);
  await input.fill("下一条");
  await button.click();
  await expect(button).toHaveText("发送");
  await expect(replies.nth(1).locator("p")).toHaveText(["模拟回复", "已停止输出"]);
  await expect(page.getByRole("alert")).toHaveCount(0);
  await expect(input).toHaveValue("下一条");

  await button.click();
  await expect(replies.nth(2).locator("p")).toHaveText(["模拟回复"]);
});

test("login redirect parameters cannot navigate to an external URL", async ({ page }) => {
  await mockServer(page);
  await page.goto("/#/login?redirect=https%3A%2F%2Fexample.invalid");
  await signIn(page);
  await expect(page).toHaveURL(/#\/$/);
});
