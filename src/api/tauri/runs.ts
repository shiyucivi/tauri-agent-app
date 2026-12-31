import { invoke } from "@tauri-apps/api/core";
import type { AgentProgress, RunErrorCode, TokenUsage } from "./agent";

export type RunUsage = Partial<TokenUsage> & {
  reportedRounds: number;
  summaryUsage?: { requests: number; reported: number; tokens: Partial<TokenUsage> };
};
export type RunMetrics = {
  rounds: number | null;
  toolCalls: number | null;
  usage: RunUsage | null;
  durationMs: number | null;
  startedAt: string | null;
  finishedAt: string | null;
};
export type RunInfo = {
  runId: string;
  attempt: number;
  model: string;
  status: "succeeded" | "failed" | "cancelled";
  selected: boolean;
  errorCode: RunErrorCode | null;
  metrics: RunMetrics;
};
export type RunDetail = RunInfo & { exchangeId: string; assistant: string | null };
type EventPage = { runId: string; events: AgentProgress[]; nextCursor: number | null };

export function listRuns(connectionId: string, exchangeId: string) {
  return invoke<RunInfo[]>("history_list_runs", { connectionId, exchangeId });
}

export function loadRun(connectionId: string, runId: string) {
  return invoke<RunDetail>("history_load_run", { connectionId, runId });
}

export function loadRunEvents(connectionId: string, runId: string, cursor = 0) {
  return invoke<EventPage>("history_run_events", { connectionId, runId, cursor });
}
