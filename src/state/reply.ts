import type { AgentProgress, RoundMetrics, ToolArguments } from "../api/tauri/agent";

export const toolLabels = {
  generating: "正在准备",
  ready: "等待执行",
  running: "执行中",
  succeeded: "已完成",
  failed: "失败",
  stopped: "已停止",
  skipped: "未执行",
};
const toolStages = {
  toolCallGenerating: "generating",
  toolCallReady: "ready",
  toolCallStarted: "running",
} as const;
type ToolProgress = {
  callId: string;
  name: string;
  status: keyof typeof toolLabels;
  parameters?: { values: ToolArguments; preview: boolean };
};
export type Round = { number: number; content: string; tools: ToolProgress[]; metrics?: RoundMetrics };

type Progress = { rounds: Round[]; waiting: boolean; cancelled: boolean };

export function closePendingTools(reply: Progress) {
  const round = reply.rounds[reply.rounds.length - 1];
  if (!round) return;
  for (const tool of round.tools) {
    if (tool.status === "generating" || tool.status === "ready") {
      tool.status = reply.cancelled ? "stopped" : "skipped";
    } else if (tool.status === "running") {
      tool.status = reply.cancelled ? "stopped" : "failed";
    }
  }
}

export function updateReply(reply: Progress, event: AgentProgress) {
  if (event.type === "runStarted") return;
  if (event.type === "roundStarted") {
    closePendingTools(reply);
    reply.rounds.push({ number: event.round, content: "", tools: [] });
    reply.waiting = true;
    return;
  }
  const round = reply.rounds[event.round - 1]!;
  reply.waiting = false;
  switch (event.type) {
    case "roundCompleted":
      round.metrics = { usage: event.usage, context: event.context };
      break;
    case "textDelta":
      round.content += event.content;
      break;
    case "toolCallGenerating":
    case "toolCallReady":
    case "toolCallStarted":
    case "toolCallFinished": {
      const status = event.type === "toolCallFinished"
        ? (event.success ? "succeeded" : "failed")
        : toolStages[event.type];
      // Some providers only report calls in the completed response.
      let tool = round.tools.find((item) => item.callId === event.callId);
      if (!tool) {
        tool = { callId: event.callId, name: event.name, status };
        round.tools.push(tool);
      }
      tool.name = event.name;
      tool.status = status;
      if ("arguments" in event) {
        // Always replace the preview, even when the final arguments cannot be shown.
        tool.parameters = event.arguments
          ? { values: event.arguments, preview: event.type === "toolCallReady" }
          : undefined;
      }
      break;
    }
  }
}
