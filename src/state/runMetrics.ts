import type { RunMetrics, RunUsage } from "../api/tauri/runs";
import type { RoundMetrics, TokenUsage } from "../api/tauri/agent";

const format = (n: number) => n.toLocaleString("zh-CN");

export function formatDuration(ms: number | null) {
  if (ms === null) return "耗时未记录";
  if (ms < 1000) return `耗时 ${ms} 毫秒`;
  if (ms < 60000) return `耗时 ${(ms / 1000).toFixed(2)} 秒`;
  return `耗时 ${Math.floor(ms / 60000)} 分 ${Math.floor(ms / 1000) % 60} 秒`;
}

// Missing counters in legacy records are unknown. Never substitute a token estimate.
export function formatUsage({ rounds, usage }: Pick<RunMetrics, "rounds" | "usage">) {
  const summary = usage?.summaryUsage;
  const reported = (usage?.reportedRounds ?? 0) + (summary?.reported ?? 0);
  if (!usage || !reported) return "Token 用量未上报";
  const requests = (rounds ?? usage.reportedRounds) + (summary?.requests ?? 0);
  const count = (key: keyof TokenUsage) => {
    const main = usage.reportedRounds ? usage[key] : 0;
    const extra = summary?.reported ? summary.tokens?.[key] : 0;
    return main == null || extra == null ? null : main + extra;
  };
  const total = count("totalTokens");
  const input = count("inputTokens");
  const output = count("outputTokens");
  const parts = [total == null ? "Token 总量未上报" : `${format(total)} Token`];
  if (input != null) parts.push(`输入 ${format(input)}`);
  if (output != null) parts.push(`输出 ${format(output)}`);
  const coverage = reported < requests ? `（仅 ${reported}/${requests} ${summary?.requests ? "次请求" : "轮"}已上报）` : "";
  return parts.join(" · ") + coverage;
}

// Combine main and summary counters separately, just like agent_history.run_usage.
// Ignore estimated context size and preserve missing fields in historical events.
export function collectUsage(rounds: { metrics?: RoundMetrics }[]): RunUsage {
  const sum: RunUsage = { reportedRounds: 0 };
  function add(target: Partial<TokenUsage>, source: TokenUsage, first: boolean) {
    for (const key of ["inputTokens", "outputTokens", "totalTokens"] as const) {
      if (first) target[key] = source[key];
      else if (target[key] != null && source[key] != null) target[key] += source[key];
      else delete target[key];
    }
  }
  for (const { metrics } of rounds) {
    if (metrics?.usage) {
      add(sum, metrics.usage, sum.reportedRounds === 0);
      sum.reportedRounds++;
    }
    const summary = metrics?.context?.summaryUsage;
    if (!summary?.requests) continue;
    const extra = sum.summaryUsage ??= { requests: 0, reported: 0, tokens: {} };
    if (summary.reported && summary.tokens) add(extra.tokens, summary.tokens, !extra.reported);
    extra.requests += summary.requests;
    extra.reported += summary.reported;
  }
  return sum;
}
