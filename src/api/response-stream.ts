import { Channel, invoke } from "@tauri-apps/api/core";

type ResponseStreamOutcome = "done" | "cancelled";

type ResponseStreamEvent =
  | { type: "started" }
  | { type: "delta"; content: string }
  | { type: ResponseStreamOutcome }
  | { type: "error"; message: string };

export function streamResponse(
  model: string,
  message: string,
  onChunk: (content: string) => void,
  signal?: AbortSignal,
): Promise<ResponseStreamOutcome | undefined> {
  if (signal?.aborted) return Promise.resolve(undefined);

  return new Promise((resolve, reject) => {
    let settled = false;
    let started = false;
    const settle = () => {
      if (settled) return false;
      settled = true;
      signal?.removeEventListener("abort", cancel);
      return true;
    };
    const finish = (outcome?: ResponseStreamOutcome) => {
      if (settle()) resolve(outcome);
    };
    const fail = (error: unknown) => {
      if (settle()) reject(error);
    };
    const cancel = () => {
      if (started && !settled) {
        void invoke<void>("cancel_response_stream", { channelId: onEvent.id }).catch(fail);
      }
    };
    const onEvent = new Channel<ResponseStreamEvent>((event) => {
      if (settled) return;
      switch (event.type) {
        case "started":
          started = true;
          if (signal?.aborted) cancel();
          break;
        case "delta":
          if (signal?.aborted) break;
          try {
            onChunk(event.content);
          } catch (error) {
            fail(error);
          }
          break;
        case "done":
        case "cancelled":
          finish(event.type);
          break;
        case "error":
          if (signal?.aborted) finish();
          else fail(event.message);
          break;
      }
    });
    signal?.addEventListener("abort", cancel, { once: true });
    // Channel delivery may finish after the invoke promise resolves.
    void invoke<void>("response_stream", {
      model,
      message,
      onEvent,
    }).catch(fail);
  });
}
