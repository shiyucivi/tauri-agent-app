import { Channel, invoke } from "@tauri-apps/api/core";

type ResponseStreamEvent =
  | { type: "delta"; content: string }
  | { type: "done" }
  | { type: "error"; message: string };

export function streamResponse(
  model: string,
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
    const onEvent = new Channel<ResponseStreamEvent>((event) => {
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
    void invoke<void>("response_stream", {
      model,
      message,
      onEvent,
    }).catch(fail);
  });
}
