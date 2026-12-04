export interface ModelConfigInput {
  name: string;
  model: string;
  baseUrl: string;
  apiKey: string;
}

export interface ModelConfig extends ModelConfigInput {
  id: string;
}

export interface ModelConfigSummary extends Omit<ModelConfig, "apiKey"> {
  hasApiKey: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface ModelSettings {
  models: ModelConfigSummary[];
  selectedModelId: string;
}

export const MODEL_SELECTION_STORAGE_KEY = "tauri-agent-app:model-selection:v1";

export function normalizeModelConfigInput(value: unknown): ModelConfigInput {
  if (!value || typeof value !== "object") throw new Error("模型配置格式无效。");
  const fields = ["name", "model", "baseUrl", "apiKey"] as const;
  if (!fields.every((key) => typeof (value as Record<string, unknown>)[key] === "string")) {
    throw new Error("模型配置字段不完整。");
  }
  const config = value as ModelConfigInput;
  const name = config.name.trim();
  const model = config.model.trim();
  if (!name || !model) throw new Error("请输入配置名称和模型 ID。");
  if ([...name].length > 100 || [...model].length > 255 || name.includes("\0") || model.includes("\0")) {
    throw new Error("配置名称最多 100 字符，模型 ID 最多 255 字符，且不能包含空字符。");
  }
  let url: URL;
  try { url = new URL(config.baseUrl.trim()); }
  catch { throw new Error("请输入有效的 API 地址，例如 https://api.openai.com/v1。"); }
  if (!["https:", "http:"].includes(url.protocol) || !url.hostname || url.username || url.password || url.search || url.hash) {
    throw new Error("API 地址须为 HTTP 或 HTTPS 根地址，不能包含账号、密码、查询参数或片段。");
  }
  const baseUrl = url.href.replace(/\/+$/, "");
  if ([...config.baseUrl.trim()].length > 2048 || [...baseUrl].length > 2048 || config.baseUrl.includes("\0")) {
    throw new Error("API 地址最多 2048 字符，且不能包含空字符。");
  }
  const apiKey = config.apiKey.trim();
  if (apiKey.length > 4096 || !/^[\x20-\x7e]*$/.test(apiKey)) {
    throw new Error("API Key 最多 4096 字符，且只能包含可打印的英文字符。");
  }
  return { name, model, baseUrl, apiKey };
}

export function loadSelectedModelId(userId: string): string {
  return localStorage.getItem(`${MODEL_SELECTION_STORAGE_KEY}:user:${userId}`) ?? "";
}

export function saveSelectedModelId(userId: string, id: string): void {
  localStorage.setItem(`${MODEL_SELECTION_STORAGE_KEY}:user:${userId}`, id);
}
