import { Channel, invoke } from "@tauri-apps/api/core";

const errors = {
  invalidRequest: "请选择模型并输入消息。",
  contextExceeded: "当前问题和工具记录已超出上下文预算，请缩短输入或拆分任务。",
  requestBuild: "无法构建模型请求，请检查模型配置。",
  modelRequest: "模型请求失败，请检查网络、模型配置和服务状态。",
  streamInterrupted: "模型连接中断",
  incomplete: "模型未完成本轮回复。",
  refused: "模型拒绝回答该请求。",
  protocol: "模型返回的数据或工具调用顺序异常。",
  emptyAnswer: "模型没有返回有效回答。",
  maxRoundsExceeded: "已达到模型轮次上限。",
  maxToolCallsExceeded: "已达到工具调用次数上限。",
  cancelled: "任务已停止。",
};

export type RunErrorCode = Exclude<keyof typeof errors, "cancelled">;

export function failureMessage(code: RunErrorCode) {
  return errors[code] ?? "Agent 运行失败。";
}

export class AgentRunFailure extends Error {}

type ToolCall = { round: number; callId: string; name: string };
export type ToolArguments = Record<string, unknown>;
export type TokenUsage = { inputTokens: number; outputTokens: number; totalTokens: number };
export type SavedRun = { exchangeId: string; runId: string; durationMs: number };
type RunOutcome = { answer: string | null; saved: SavedRun | null };
export type RoundMetrics = {
  usage: TokenUsage | null;
  context: {
    estimatedInputTokens: number;
    inputBudget: number;
    omittedExchanges: number;
    summarizedExchanges: number;
    summaryTokens: number;
    summaryUsage: { requests: number; reported: number; tokens: TokenUsage };
  } | null;
};
export type AgentProgress = { runId: string } & (
  | { type: "runStarted" }
  | { type: "roundStarted"; round: number }
  | { type: "textDelta"; round: number; content: string }
  | ({ type: "roundCompleted"; round: number; toolCalls: number } & RoundMetrics)
  | ({ type: "toolCallGenerating" } & ToolCall)
  | ({ type: "toolCallReady" | "toolCallStarted"; arguments: ToolArguments | null } & ToolCall)
  | ({ type: "toolCallFinished"; success: boolean } & ToolCall)
);
type AgentEvent = AgentProgress | ({ runId: string } & (
  | { type: "runCompleted"; rounds: number; toolCalls: number }
  | { type: "runCancelled" }
  | { type: "runFailed"; error: RunErrorCode }
));

/** Returns the final round's complete answer, or null when stopped. */
export async function runAgent(
  model: string,
  message: string,
  onProgress: (event: AgentProgress) => void,
  signal?: AbortSignal,
  sessionId?: string,
  retryRunId?: string,
  onSaved?: (saved: SavedRun) => void,
): Promise<string | null> {
  if (signal?.aborted) return null;
  const onEvent = new Channel<AgentEvent>();
  // A stop click can reach Rust after it has already committed this session's answer.
  const afterStop: AgentProgress[] = [];
  let started = false;
  let finished = false;
  let cancel: (() => void) | undefined;
  const terminal = new Promise<"runCompleted" | "runCancelled" | AgentRunFailure>((resolve, reject) => {
    // RunStarted acknowledges that Rust has registered this channel for cancellation.
    cancel = () => {
      if (started && !finished) {
        void invoke<void>("agent_cancel", { channelId: onEvent.id }).catch(reject);
      }
    };
    signal?.addEventListener("abort", cancel, { once: true });
    onEvent.onmessage = (event) => {
      if (finished) return;
      switch (event.type) {
        case "runCompleted":
        case "runCancelled":
          finished = true;
          resolve(signal?.aborted && !sessionId ? "runCancelled" : event.type);
          return;
        case "runFailed":
          finished = true;
          // A model failure still has a pending history commit. Wait for the IPC
          // result so storage errors surface and the turn lock has been released.
          if (signal?.aborted && !sessionId) resolve("runCancelled");
          else resolve(new AgentRunFailure(failureMessage(event.error)));
          return;
        case "runStarted":
          started = true;
          if (signal?.aborted) cancel?.();
          break;
      }
      if (signal?.aborted && !(sessionId && event.type === "runStarted")) {
        if (sessionId) afterStop.push(event);
        return;
      }
      try {
        onProgress(event);
      } catch (error) {
        cancel?.();
        finished = true;
        reject(error);
      }
    };
  });

  try {
    // The IPC return value and ordered channel events can arrive in either order.
    const [status, { answer, saved }] = await Promise.all([
      terminal,
      invoke<RunOutcome>("agent_run", {
        model, message, onEvent, sessionId, ...(retryRunId ? { retryRunId } : {}),
      }),
    ]);
    if (saved) onSaved?.(saved);
    if (status instanceof AgentRunFailure) throw status;
    if (status === "runCancelled" || (signal?.aborted && answer === null)) return null;
    if (answer === null) throw new Error(errors.emptyAnswer);
    for (const event of afterStop) onProgress(event);
    return answer;
  } finally {
    finished = true;
    if (cancel) signal?.removeEventListener("abort", cancel);
  }
}
