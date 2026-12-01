import { test, expect } from "@playwright/test";

const user = { id: "browser-test-user", email: "browser@example.test", display_name: "测试用户", created_at: "2026-11-29T00:00:00Z" };

test("login, settings navigation and logout preserve only device settings", async ({ page }) => {
  const errors: string[] = [];
  page.on("pageerror", error => errors.push(error.message));
  await page.route("http://127.0.0.1:3000/api/auth/**", async route => {
    const headers = {
      "access-control-allow-origin": "http://127.0.0.1:1420",
      "access-control-allow-methods": "GET, POST, OPTIONS",
      "access-control-allow-headers": "content-type, authorization",
    };
    if (route.request().method() === "OPTIONS") return route.fulfill({ status: 204, headers });
    const path = new URL(route.request().url()).pathname;
    if (path.endsWith("/logout")) return route.fulfill({ status: 204, headers });
    if (path.endsWith("/login")) {
      const input = route.request().postDataJSON();
      if (input.password !== "correct-password") {
        return route.fulfill({ status: 401, headers, json: { message: "邮箱或密码不正确。" } });
      }
      return route.fulfill({ headers, json: { access_token: "browser-access-token", refresh_token: "browser-refresh-token", token_type: "bearer", expires_in: 3600, user } });
    }
    return route.fulfill({ headers, json: user });
  });
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect(page.getByRole("button", { name: "登录", exact: true })).toBeDisabled();
  await page.getByRole("textbox", { name: "邮箱" }).fill(user.email);
  await page.locator("#login-password").fill("wrong-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByRole("alert")).toHaveText("邮箱或密码不正确。");
  await expect(page.locator("#login-password")).toHaveValue("");
  await page.locator("#login-password").fill("correct-password");
  await page.getByRole("button", { name: "显示密码" }).click();
  await expect(page.locator("#login-password")).toHaveAttribute("type", "text");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByRole("heading", { name: "AI Agent", exact: true })).toBeVisible();
  const stored = await page.evaluate(() => JSON.stringify({ ...localStorage, ...sessionStorage }));
  expect(stored).not.toContain("browser-access-token");
  expect(stored).not.toContain("browser-refresh-token");
  expect(stored).not.toContain("correct-password");
  await page.getByRole("textbox", { name: "消息", exact: true }).fill("保留这条草稿");
  await page.getByRole("button", { name: "用户设置" }).click();
  await page.getByRole("menuitem", { name: "设置", exact: true }).click();
  await expect(page.getByRole("heading", { name: "模型配置", exact: true })).toBeVisible();
  await page.getByRole("button", { name: "新增模型", exact: true }).click();
  await page.getByRole("textbox", { name: "配置名称" }).fill("测试模型");
  await page.getByRole("textbox", { name: "模型 ID" }).fill("test-model");
  await page.getByRole("button", { name: "保存配置" }).click();
  await expect(page.getByRole("heading", { name: "测试模型" })).toBeVisible();
  await page.getByRole("button", { name: "返回对话" }).click();
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("保留这条草稿");
  await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("测试模型");
  await page.getByRole("button", { name: "用户设置" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  await expect(page.getByRole("log")).toHaveCount(0);
  await page.getByRole("textbox", { name: "邮箱" }).fill(user.email);
  await page.locator("#login-password").fill("correct-password");
  await page.getByRole("button", { name: "登录", exact: true }).click();
  await expect(page.getByRole("textbox", { name: "消息", exact: true })).toHaveValue("");
  await expect(page.getByRole("combobox", { name: "选择模型" })).toContainText("测试模型");
  expect(errors).toEqual([]);
});

test("login page fits the viewport and restores a logged-out state after reload", async ({ page }) => {
  await page.goto("/");
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  const fits = await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
  expect(fits).toBe(true);
  await page.reload();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
});
