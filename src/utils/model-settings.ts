export interface ModelConfig {
  id: string;
  name: string;
  model: string;
  baseUrl: string;
  apiKey: string;
}

export interface ModelSettings {
  models: ModelConfig[];
  selectedModelId: string;
}

export const MODEL_STORAGE_KEY = "tauri-agent-app:model-settings:v1";
let activeUserId: string | null = null;

export function setModelSettingsUser(userId: string | null) {
  activeUserId = userId;
}

function storageKey() {
  return activeUserId ? `${MODEL_STORAGE_KEY}:user:${activeUserId}` : MODEL_STORAGE_KEY;
}

export function normalizeModelConfig(value: unknown): ModelConfig {
  if (!value || typeof value !== "object") {
    throw new Error("模型配置格式无效。");
  }
  const fields = ["id", "name", "model", "baseUrl", "apiKey"] as const;
  if (!fields.every((key) => typeof (value as Record<string, unknown>)[key] === "string")) {
    throw new Error("模型配置字段不完整。");
  }
  const config = value as ModelConfig;
  if (!config.id.trim() || !config.name.trim() || !config.model.trim()) {
    throw new Error("请输入配置名称和模型 ID。");
  }
  let url: URL;
  try {
    url = new URL(config.baseUrl.trim());
  } catch {
    throw new Error("请输入有效的 API 地址，例如 https://api.openai.com/v1。");
  }
  if (!["https:", "http:"].includes(url.protocol) || url.username || url.password || url.search || url.hash) {
    throw new Error("API 地址须为 HTTP 或 HTTPS 根地址，不能包含账号、密码、查询参数或片段。");
  }
  return {
    id: config.id.trim(),
    name: config.name.trim(),
    model: config.model.trim(),
    baseUrl: url.href.replace(/\/+$/, ""),
    apiKey: config.apiKey.trim(),
  };
}

function normalizeSettings(value: unknown): ModelSettings {
  if (!value || typeof value !== "object") throw new Error("本地模型配置格式无效。");
  const config = value as Record<string, unknown>;
  if (!Array.isArray(config.models) || typeof config.selectedModelId !== "string") {
    throw new Error("本地模型配置格式无效。");
  }
  const models = config.models.map(normalizeModelConfig);
  if (new Set(models.map((model) => model.id)).size !== models.length) {
    throw new Error("本地模型配置中存在重复标识。");
  }
  return {
    models,
    selectedModelId: models.some((model) => model.id === config.selectedModelId)
      ? config.selectedModelId
      : (models[0]?.id ?? ""),
  };
}

export function loadModelSettings(): ModelSettings {
  const saved = localStorage.getItem(storageKey());
  return saved === null
    ? { models: [], selectedModelId: "" }
    : normalizeSettings(JSON.parse(saved));
}

export function saveModelSettings(settings: ModelSettings): ModelSettings {
  const normalized = normalizeSettings(settings);
  localStorage.setItem(storageKey(), JSON.stringify(normalized));
  return normalized;
}
