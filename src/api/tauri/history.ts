import { invoke } from "@tauri-apps/api/core";
import type { RunErrorCode } from "./agent";
import type { RunMetrics } from "./runs";

export type SessionInfo = { id: string; title: string; model: string };
export type AnswerVersion = { runId: string; model: string };
export type SavedExchange = {
  versions: AnswerVersion[];
  exchangeId: string;
  runId: string;
  model: string;
  user: string;
  metrics: RunMetrics;
} & (
  | { status: "succeeded"; assistant: string; errorCode: null }
  | { status: "failed"; assistant: null; errorCode: RunErrorCode }
  | { status: "cancelled"; assistant: null; errorCode: null }
);

type HistoryCredentials = { apiUrl: string; accessToken: string; userId: string };

export function connectHistory(connectionId: string, { apiUrl, accessToken, userId }: HistoryCredentials) {
  return invoke<SessionInfo[]>("session_connect", { connectionId, apiUrl, accessToken, userId });
}

export function refreshHistory(connectionId: string, accessToken: string) {
  return invoke<void>("session_refresh", { connectionId, accessToken });
}

export function disconnectHistory(connectionId: string) {
  return invoke<void>("session_disconnect", { connectionId });
}

export function openSession(connectionId: string, sessionId: string) {
  return invoke<SavedExchange[]>("session_open", { connectionId, sessionId });
}

export function selectAnswer(connectionId: string, sessionId: string, displayedRunId: string, runId: string) {
  return invoke<SavedExchange>("session_select_run", { connectionId, sessionId, displayedRunId, runId });
}

export function createSession(connectionId: string): Promise<string> {
  return invoke<string>("session_create", { connectionId });
}

export function deleteSession(connectionId: string, sessionId: string): Promise<boolean> {
  return invoke<boolean>("session_delete", { connectionId, sessionId });
}
