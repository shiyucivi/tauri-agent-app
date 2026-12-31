import { test, expect, type Page } from "@playwright/test";

const user = { id: "browser-test-user", email: "browser@example.test", display_name: "测试用户", created_at: "2026-11-29T00:00:00Z" };

async function mockServer(page: Page) {
  const requests: string[] = [];
  const headers = {
    "access-control-allow-origin": new URL(test.info().project.use.baseURL!).origin,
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
    const pending = new Map<number, () => void>();
    const sessions = new Set<string>();
    type Version = { model: string; runId: string };
    type Saved = Version & { exchangeId: string; attempt: number; metrics: unknown; user: string; assistant: string | null; events: unknown[]; versions: Version[];
      status: string; errorCode: unknown };
    const saved = new Map<string, { title: string; model: string; exchanges: Saved[] }>();
    const answers = new Map<string, Saved>();
    const snapshot = ({ events, ...item }: Saved) => item;
    const info = (item: Saved) => {
      const { user, assistant, versions, ...run } = snapshot(item);
      const selected = !!assistant && Array.from(saved.values()).some(c => c.exchanges.some(e => e.runId === item.runId));
      return { ...run, selected };
    };
    Object.defineProperty(window, "isTauri", { value: true });
    let nextSession = 0;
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
      async invoke(command: string, args: { apiUrl: string; accessToken: string; userId: string; sessionId: string; model: string; message: string; onEvent: { id: number }; channelId: number; retryRunId?: string; runId: string; displayedRunId: string; exchangeId: string; cursor: number }) {
        if (command === "session_connect") {
          if (!args.apiUrl || new URL(args.apiUrl).origin !== args.apiUrl) throw new Error("Invalid server origin");
          if (args.accessToken !== "browser-access-token" || args.userId !== "browser-test-user") throw new Error("Invalid login");
          return Array.from(saved, ([id, { title, model }]) => ({ id, title, model }));
        }
        if (command === "session_disconnect") {
          sessions.clear();
          return;
        }
        if (command === "session_open") {
          const chat = saved.get(args.sessionId);
          if (!chat) throw new Error("Deleted session");
          sessions.add(args.sessionId);
          return chat.exchanges.map(snapshot);
        }
        if (command.startsWith("history_")) {
          scope.responseInvocations.push({ command, runId: args.runId, cursor: args.cursor });
          if (command === "history_list_runs") {
            return Array.from(answers.values()).filter(r => r.exchangeId === args.exchangeId).reverse().map(info);
          }
          const run = answers.get(args.runId)!;
          if (command === "history_load_run") return { ...info(run), assistant: run.assistant };
          if (command === "history_run_events") {
            if (document.body.dataset.failPage === String(args.cursor)) {
              delete document.body.dataset.failPage;
              throw new Error("offline");
            }
            const end = args.cursor + 5;
            return { runId: args.runId, events: run.events.slice(args.cursor, end), nextCursor: run.events.length > end ? end : null };
          }
          throw new Error("Unrecognized history request");
        }
        if (command === "session_select_run") {
          const chat = saved.get(args.sessionId)!;
          const last = chat.exchanges.at(-1)!;
          if (last.runId !== args.displayedRunId || !last.versions.some(v => v.runId === args.runId)) throw new Error("Invalid version");
          const chosen = { ...answers.get(args.runId)!, versions: last.versions };
          chat.exchanges[chat.exchanges.length - 1] = chosen;
          chat.model = chosen.model;
          return snapshot(chosen);
        }
        if (command === "session_create") {
          const id = "session-" + ++nextSession;
          sessions.add(id);
          return id;
        }
        if (command === "session_delete") {
          scope.responseInvocations.push({ command, sessionId: args.sessionId });
          const removed = saved.delete(args.sessionId);
          return sessions.delete(args.sessionId) || removed;
        }
        if (command === "agent_cancel") {
          const cancel = pending.get(args.channelId);
          if (!cancel) throw new Error("Invalid cancellation channel");
          pending.delete(args.channelId);
          cancel();
          return;
        }
        if (command !== "agent_run") throw new Error("Unexpected command");
        if (!sessions.has(args.sessionId)) throw new Error("Unknown session");
        scope.responseInvocations.push({
          command, keys: Object.keys(args).sort(), sessionId: args.sessionId, model: args.model, message: args.message,
        });
        const callback = callbacks.get(args.onEvent.id)!;
        let index = 0;
        const events: unknown[] = [];
        const previous = args.retryRunId ? saved.get(args.sessionId)?.exchanges.at(-1) : undefined;
        if (args.retryRunId && (previous?.runId !== args.retryRunId || args.message !== previous.user)) throw new Error("Invalid retry");
        const exchangeId = previous?.exchangeId ?? "question-" + args.onEvent.id;
        const durationMs = 1425;
        const outcome = (answer: string | null) => ({ answer, saved: { runId: String(args.onEvent.id), durationMs, exchangeId } });
        const finalText = previous && args.model === "qwen3.8-max" ? "新版回复" : "模拟回复";
        const emit = (type: string, fields = {}) => {
          const message = { type, runId: String(args.onEvent.id), ...fields };
          if (type === "runCompleted" || type === "runFailed" || type === "runCancelled") {
            const chat = saved.get(args.sessionId) ?? { title: args.message, model: args.model, exchanges: [] as Saved[] };
            chat.model = args.model;
            const status = type === "runCompleted" ? "succeeded" : type === "runFailed" ? "failed" : "cancelled";
            const assistant = args.message === "计算" ? "结果是 6" : finalText;
            const version = { runId: message.runId, model: args.model };
            const versions = [...(previous?.versions ?? [])];
            if (status === "succeeded") versions.push(version);
            const metrics = { durationMs, startedAt: null, finishedAt: null, rounds: args.message === "计算" ? 2 : 1,
              toolCalls: args.message === "计算" ? 2 : 0,
              usage: args.message === "计算" ? { inputTokens: 10, outputTokens: 5, totalTokens: 15, reportedRounds: 1 } : null };
            const attempt = 1 + Array.from(answers.values()).filter(a => a.exchangeId === exchangeId).length;
            const run = { ...version, versions, exchangeId, attempt, metrics, user: args.message, assistant: status === "succeeded" ? assistant : null,
              status, errorCode: "error" in fields ? fields.error : null, events };
            answers.set(run.runId,run);
            if (!previous) chat.exchanges.push(run);
            else if (!previous.assistant || run.assistant) chat.exchanges[chat.exchanges.length - 1] = run;
            saved.set(args.sessionId, chat);
          } else if (!["runStarted", "toolCallGenerating", "toolCallReady"].includes(type) && !("content" in fields && fields.content === "迟到的分片")) events.push(message);
          callback({ index: index++, message });
        };
        const waitForStop = () => new Promise<ReturnType<typeof outcome>>((resolve) => {
          pending.set(args.onEvent.id, () => {
            emit("textDelta", { round: 1, content: "迟到的分片" });
            emit("runCancelled");
            callback({ index, end: true });
            resolve(outcome(null));
          });
        });
        emit("runStarted");
        emit("roundStarted", { round: 1 });
        if (args.message === "等待首片") return waitForStop();
        if (args.message === "分步计算" || args.message === "停止准备" || args.message === "准备后断流") {
          const tool = { round: 1, name: "calculator", callId: "a" };
          const advance = () => new Promise<void>((resolve) => {
            window.addEventListener("advance-tool", () => resolve(), { once: true });
          });
          emit("toolCallGenerating", tool);
          if (args.message === "停止准备") return waitForStop();
          await advance();
          emit("toolCallReady", { ...tool, arguments: { operator: "add", arg1: 2, arg2: 3 } });
          if (args.message === "准备后断流") {
            emit("runFailed", { error: "streamInterrupted" });
            callback({ index, end: true });
            return outcome(null);
          }
          await advance();
          emit("roundCompleted", { round: 1, toolCalls: 1,
            usage: { inputTokens: 57, outputTokens: 44, totalTokens: 101 },
            context: { estimatedInputTokens: 70, inputBudget: 500, omittedExchanges: 0 },
          });
          emit("toolCallStarted", { ...tool, arguments: { operator: "multiply", arg1: 2, arg2: 3 } });
          await advance();
          emit("toolCallFinished", { ...tool, success: true });
          emit("roundStarted", { round: 2 });
          emit("textDelta", { round: 2, content: "结果是 6" });
          emit("roundCompleted", { round: 2, toolCalls: 0,
            usage: { inputTokens: 183, outputTokens: 16, totalTokens: 199 },
            context: { estimatedInputTokens: 204, inputBudget: 500, omittedExchanges: 3,
              summarizedExchanges: 3, summaryTokens: 60,
              summaryUsage: { requests: 1, reported: 1, tokens: { inputTokens: 300, outputTokens: 30, totalTokens: 330 } } },
          });
          emit("runCompleted", { rounds: 2, toolCalls: 1 });
          callback({ index, end: true });
          return outcome("结果是 6");
        }
        if (args.message === "计算" || args.message === "停止计算") {
          emit("textDelta", { round: 1, content: "先计算" });
          emit("roundCompleted", { round: 1, toolCalls: 2,
            usage: { inputTokens: 10, outputTokens: 5, totalTokens: 15 }, context: null,
          });
          for (const callId of ["a", "b"]) {
            const tool = { round: 1, name: "calculator", callId };
            emit("toolCallStarted", {
              ...tool,
              arguments: callId === "a"
                ? { operator: "divide", arg1: -1.5, arg2: 0 }
                : { operator: "multiply", arg1: 2, arg2: 3 },
            });
            if (args.message === "停止计算") return waitForStop();
            emit("toolCallFinished", { ...tool, success: callId === "b" });
          }
          emit("roundStarted", { round: 2 });
          emit("textDelta", { round: 2, content: "结果" });
          emit("roundCompleted", { round: 2, toolCalls: 0, usage: null, context: null });
          emit("runCompleted", { rounds: 2, toolCalls: 2 });
          callback({ index, end: true });
          return outcome("结果是 6");
        }
        emit("textDelta", { round: 1, content: finalText });
        if (args.message === "已收到分片") return waitForStop();
        if (args.message === "会失败" && (!previous || previous.versions.length > 1)) {
          emit("runFailed", { error: "streamInterrupted" });
          callback({ index, end: true });
          return outcome(null);
        }
        emit("roundCompleted", { round: 1, toolCalls: 0, usage: null,
          context: { estimatedInputTokens: 50, inputBudget: 500, omittedExchanges: 0 },
        });
        emit("runCompleted", { rounds: 1, toolCalls: 0 });
        callback({ index, end: true });
        return outcome(finalText);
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
  await expect(page.getByRole("log")).toContainText("Token 用量未上报");
  await selector.click();
  await expect(page.getByRole("option")).toHaveCount(2);
  await page.getByRole("option", { name: "qwen3.8-max" }).click();
  await expect(selector).toHaveText("qwen3.8-max");
  await input.fill("会失败");
  await send.click();
  await expect(page.getByRole("alert")).toHaveText("模型连接中断");
  await expect(page.locator('[data-role="assistant"] p')).toHaveText(["模拟回复", "模拟回复", "模型连接中断"]);
  expect(await page.evaluate(() => (window as unknown as { responseInvocations: unknown[] }).responseInvocations)).toEqual([
    { command: "agent_run", keys: ["message", "model", "onEvent", "sessionId"], sessionId: "session-1", model: "qwen3.8-flash", message: "你好" },
    { command: "agent_run", keys: ["message", "model", "onEvent", "sessionId"], sessionId: "session-1", model: "qwen3.8-max", message: "会失败" },
  ]);
  expect(requests).toEqual(["/api/auth/login"]);
});

test("retry, regenerate with another model and persist the selected answer", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const log = page.getByRole("log");
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const sidebar = page.getByRole("complementary");
  const action = (name: string) => log.getByRole("button", { name, exact: true });
  await input.fill("会失败");
  await page.locator("#send-button").click();
  await expect(log.getByRole("alert")).toBeVisible();
  await input.fill("保留草稿");
  await action("重试").click();
  await expect(action("重新生成")).toBeVisible();
  await expect(log.getByRole("alert")).toHaveCount(0);
  await action("选择模型并重新生成").click();
  await page.getByRole("menuitem", { name: "qwen3.8-max" }).click();
  await expect(log).toContainText("新版回复");
  await expect(log).toContainText("2 / 2");
  await expect(log.locator('[data-role="user"]')).toHaveCount(1);
  await expect(input).toHaveValue("保留草稿");
  await action("重新生成").click();
  await expect(page.getByRole("alert")).toHaveText("模型连接中断");
  await expect(log).toContainText("新版回复");
  await action("执行历史").click();
  const attempts = log.locator("[data-attempt]");
  await expect(attempts).toHaveCount(4);
  await expect(attempts.first()).toContainText("失败");
  await expect(attempts.nth(1)).toContainText("已选用");
  await log.getByRole("button", { name: /第 2 次执行/ }).click();
  await expect(attempts.nth(2)).toContainText("模拟回复");
  await expect(log).toContainText("2 / 2");
  await expect(input).toHaveValue("保留草稿");
  await expect(attempts.nth(1)).toContainText("已选用");
  await action("上一个版本").click();
  await expect(log).toContainText("1 / 2");
  await expect(log).toContainText("模拟回复");
  await expect(log).not.toContainText("新版回复");
  await sidebar.getByRole("button", { name: "用户菜单" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await signIn(page);
  await sidebar.getByRole("button", { name: "会失败", exact: true }).click();
  await expect(log).toContainText("1 / 2");
  await action("下一个版本").click();
  await expect(log).toContainText("新版回复");
  await input.fill("继续");
  await page.locator("#send-button").click();
  await expect(log.locator('[data-role="user"]')).toHaveCount(2);
  await expect(action("上一个版本")).toHaveCount(0);
});

test("failed and stopped replies retain partial text and terminal state after reopening", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const button = page.locator("#send-button");
  const log = page.getByRole("log");
  const sidebar = page.getByRole("complementary");
  await input.fill("会失败");
  await button.click();
  await expect(log.getByRole("alert")).toHaveText("模型连接中断");
  await input.fill("停止计算");
  await button.click();
  await expect(log.locator("[data-tool]")).toBeVisible();
  await button.click();
  await expect(log).toContainText("已停止输出");
  await sidebar.getByRole("button", { name: "用户菜单" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await signIn(page);
  await sidebar.getByRole("button", { name: "会失败", exact: true }).click();
  await expect(log.getByRole("alert")).toHaveText("模型连接中断");
  await expect(log).not.toContainText("模拟回复");
  await expect(log).not.toContainText("先计算");
  for (const history of await log.locator("[data-run-history]").all()) {
    await history.getByRole("button", { name: "执行历史" }).click();
    await history.getByRole("button", { name: /第 1 次执行/ }).click();
  }
  await expect(log).toContainText("模拟回复");
  await expect(log).toContainText("先计算");
  await expect(log.locator("[data-tool]")).toContainText("已停止");
  await expect(log).toContainText("已停止输出");
  await expect(log).not.toContainText("迟到的分片");
});

test("logout preserves committed history, reopening restores tools and model, explicit deletion persists", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const button = page.locator("#send-button");
  const log = page.getByRole("log");
  const sidebar = page.getByRole("complementary");
  const selector = page.getByRole("combobox", { name: "选择模型" });
  const calls = () => page.evaluate(() =>
    (window as unknown as { responseInvocations: {command: string; sessionId: string}[] })
      .responseInvocations.map(({ command, sessionId }) => [command, sessionId]));
  await input.fill("计算");
  await button.click();
  await expect(log).toContainText("结果是 6");
  await input.fill("再加 4");
  await sidebar.getByRole("button", { name: "新建对话" }).click();
  await expect(input).toHaveValue("");
  await expect(log).toBeEmpty();
  await selector.click();
  await page.getByRole("option", { name: "qwen3.8-max" }).click();
  await input.fill("等待首片");
  await button.click();
  await expect(log).toContainText("正在思考");
  await sidebar.getByRole("button", { name: "计算", exact: true }).click();
  await expect(selector).toHaveText("qwen3.8-flash");
  await expect(input).toHaveValue("再加 4");
  await expect(log.locator("[data-tool]")).toHaveCount(2);
  await button.click();
  await expect(log).toContainText("模拟回复");
  await expect(log).not.toContainText("等待首片");
  await sidebar.getByRole("button", { name: "等待首片", exact: true }).click();
  await expect(selector).toHaveText("qwen3.8-max");
  await expect(button).toHaveText("停止");
  await button.click();
  await expect(log).toContainText("已停止输出");
  await sidebar.getByRole("button", { name: "删除对话 等待首片" }).click();
  await sidebar.getByRole("button", { name: "确认删除" }).click();
  await expect(log).toContainText("再加 4");
  await expect(sidebar).not.toContainText("等待首片");
  await sidebar.getByRole("button", { name: "用户菜单" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await expect(page.getByRole("heading", { name: "欢迎回来" })).toBeVisible();
  expect(await calls()).toEqual([
    ["agent_run", "session-1"], ["agent_run", "session-2"], ["agent_run", "session-1"],
    ["session_delete", "session-2"],
  ]);
  await signIn(page);
  await expect(log).toBeEmpty();
  await sidebar.getByRole("button", { name: "计算", exact: true }).click();
  await expect(log).toContainText("再加 4");
  await expect(log).toContainText("结果是 6");
  await expect(log).toContainText("15 Token · 输入 10 · 输出 5（仅 1/2 轮已上报）");
  await expect(log).toContainText("耗时 1.43 秒");
  await expect(log.locator("[data-tool]")).toHaveCount(0);
  const history = log.locator("[data-run-history]").first();
  const readCalls = () => page.evaluate(() => (window as any).responseInvocations
    .filter((r: any) => r.command.startsWith("history_")).map((r: any) => [r.command, r.cursor ?? null]));
  expect(await readCalls()).toEqual([]);
  await history.getByRole("button", { name: "执行历史" }).click();
  await expect(history).toContainText("2 次工具调用");
  expect(await readCalls()).toEqual([["history_list_runs", null]]);
  await history.getByRole("button", { name: /第 1 次执行/ }).click();
  await expect(log.locator("[data-tool]")).toHaveCount(1);
  await page.evaluate(() => { document.body.dataset.failPage = "5"; });
  await history.getByRole("button", { name: "加载更多事件" }).click();
  await expect(history.getByRole("alert")).toBeVisible();
  await history.getByRole("button", { name: "重新读取" }).click();
  await expect(log.locator("[data-tool]")).toHaveCount(2);
  await expect(history.getByText("加载更多事件")).toHaveCount(0);
  await history.getByRole("button", { name: /第 1 次执行/ }).click();
  await history.getByRole("button", { name: /第 1 次执行/ }).click();
  expect(await readCalls()).toEqual([["history_list_runs", null], ["history_run_events", 0],
    ["history_run_events", 5], ["history_run_events", 5]]);
  await expect(input).toHaveValue("");
  await expect(selector).toHaveText("qwen3.8-flash");
  await input.fill("继续");
  await button.click();
  await expect(log.locator('[data-role="assistant"]')).toHaveCount(3);
  await sidebar.getByRole("button", { name: "删除对话 计算" }).click();
  await sidebar.getByRole("button", { name: "确认删除" }).click();
  await expect(sidebar).not.toContainText("计算");
  await sidebar.getByRole("button", { name: "用户菜单" }).click();
  await page.getByRole("menuitem", { name: "退出登录" }).click();
  await signIn(page);
  await expect(sidebar).not.toContainText("计算");
});

test("a single tool row progresses before execution and settles on stop or interruption", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const button = page.locator("#send-button");
  const replies = page.locator('[data-role="assistant"]');
  const advance = () => page.evaluate(() => window.dispatchEvent(new Event("advance-tool")));
  await input.fill("分步计算");
  await button.click();
  const tool = replies.first().locator('[data-tool="calculator"]');
  await expect(tool).toContainText("正在准备");
  await expect(tool.locator("dl")).toHaveCount(0);
  await expect(replies.first()).not.toContainText("正在思考");
  await advance();
  await expect(tool).toContainText("等待执行");
  await expect(tool).toContainText("参数预览");
  await expect(tool.locator("dd")).toHaveText(["add", "2", "3"]);
  await advance();
  await expect(tool).toContainText("执行中");
  await expect(tool).toContainText("调用参数");
  await expect(tool.locator("dd")).toHaveText(["multiply", "2", "3"]);
  await advance();
  await expect(tool).toContainText("已完成");
  await expect(tool).toHaveCount(1);
  await expect(tool.locator("dl > div")).toHaveText(["operator = multiply", "arg1 = 2", "arg2 = 3"]);
  expect(await tool.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);
  await expect(replies.first()).toContainText("结果是 6");
  const summary = replies.first().locator("summary");
  await expect(summary).toHaveText("630 Token · 输入 540 · 输出 90");
  await expect(replies.first()).toContainText("本轮摘要覆盖 3 组旧问答");
  await summary.click();
  await expect(replies.first().getByText("预估输入 204 / 500 Token")).toBeVisible();
  await expect(replies.first().getByText("含摘要 60 Token")).toBeVisible();
  await expect(replies.first().getByText("生成摘要 · 1 次请求 · 输入 300 · 输出 30")).toBeVisible();
  expect(await summary.evaluate((el) => el.scrollWidth <= el.clientWidth)).toBe(true);

  await input.fill("停止准备");
  await button.click();
  await expect(replies.nth(1)).toContainText("正在准备");
  await button.click();
  await expect(replies.nth(1).locator("[data-tool]")).toContainText("已停止");

  await input.fill("准备后断流");
  await button.click();
  await expect(replies.nth(2)).toContainText("正在准备");
  await advance();
  await expect(replies.nth(2).locator("[data-tool]")).toContainText("未执行");
  await expect(replies.nth(2).locator("[data-tool]")).toContainText("参数预览");
  await expect(page.getByRole("alert")).toHaveText("模型连接中断");
});

test("chat groups tools by round, reconciles the answer and stops running tools", async ({ page }) => {
  await mockServer(page);
  await mockTauriResponses(page);
  await page.goto("/");
  await signIn(page);
  const input = page.getByRole("textbox", { name: "消息", exact: true });
  const send = page.locator("#send-button");
  const replies = page.locator('[data-role="assistant"]');
  await input.fill("计算");
  await send.click();
  await expect(replies.first().locator("p")).toHaveText(["先计算", "结果是 6"]);
  const tools = replies.first().locator('[data-round="1"] [data-tool="calculator"]');
  await expect(tools).toHaveText([/calculator\s*失败/, /calculator\s*已完成/]);
  await expect(tools.nth(0).locator("dd")).toHaveText(["divide", "-1.5", "0"]);
  await expect(tools.nth(1).locator("dd")).toHaveText(["multiply", "2", "3"]);
  await expect(replies.first().locator('[data-round="2"]')).toHaveText("结果是 6");
  await expect(replies.first().locator("summary")).toContainText("仅 1/2 轮已上报");
  await input.fill("停止计算");
  await send.click();
  const tool = replies.nth(1).locator("[data-tool]");
  await expect(tool).toContainText("执行中");
  await send.click();
  await expect(tool).toContainText("已停止");
  await expect(replies.nth(1).locator("p")).toHaveText(["先计算", "已停止输出"]);
  await expect(send).toHaveText("发送");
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
