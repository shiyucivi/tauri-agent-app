import { invoke } from "@tauri-apps/api/core";
import type { AgentProgress } from "./agent";

export type SessionInfo = { id: string; title: string; model: string };
export type SavedExchange = { user: string; assistant: string; events: AgentProgress[] };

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

export function createSession(connectionId: string): Promise<string> {
  return invoke<string>("session_create", { connectionId });
}

export function deleteSession(connectionId: string, sessionId: string): Promise<boolean> {
  return invoke<boolean>("session_delete", { connectionId, sessionId });
}
