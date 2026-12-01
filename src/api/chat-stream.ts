import { Channel, invoke } from "@tauri-apps/api/core";
import type { ModelConfig } from "../utils/model-settings";
import { SYSTEM_PROMPT } from "../constants/system-prompt.ts";

type ChatStreamEvent =
  | { type: "delta"; content: string }
  | { type: "done" }
  | { type: "error"; message: string };

export function streamChat(
  config: Pick<ModelConfig, "baseUrl" | "apiKey" | "model">,
  message: string,
  onChunk: (content: string) => void,
): Promise<void> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const fail = (error: unknown) => {
      if (settled) return;
      settled = true;
      reject(error);
    };
    const onEvent = new Channel<ChatStreamEvent>((event) => {
      if (settled) return;
      switch (event.type) {
        case "delta":
          try {
            onChunk(event.content);
          } catch (error) {
            fail(error);
          }
          break;
        case "done":
          settled = true;
          resolve();
          break;
        case "error":
          fail(event.message);
          break;
      }
    });
    // Channel delivery may finish after the invoke promise resolves.
    void invoke<void>("chat_stream", {
      config: { ...config, systemPrompt: SYSTEM_PROMPT },
      message,
      onEvent,
    }).catch(fail);
  });
}
