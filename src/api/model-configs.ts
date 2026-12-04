import type { AuthClient } from "./auth.ts";
import { normalizeModelConfigInput, type ModelConfig, type ModelConfigInput, type ModelConfigSummary } from "../utils/model-settings.ts";

function summary(value: unknown): ModelConfigSummary {
  if (!value || typeof value !== "object") throw new Error("模型配置服务返回了无效数据。");
  const row = value as Record<string, unknown>;
  if (typeof row.id !== "string" || !row.id.trim() || typeof row.hasApiKey !== "boolean"
    || typeof row.createdAt !== "string" || !row.createdAt || typeof row.updatedAt !== "string" || !row.updatedAt) {
    throw new Error("模型配置服务返回了无效数据。");
  }
  let input: ModelConfigInput;
  try { input = normalizeModelConfigInput({ ...row, apiKey: "" }); }
  catch { throw new Error("模型配置服务返回了无效数据。"); }
  return { id: row.id, name: input.name, model: input.model, baseUrl: input.baseUrl,
    hasApiKey: row.hasApiKey, createdAt: row.createdAt, updatedAt: row.updatedAt };
}

export class ModelConfigsClient {
  private readonly auth: AuthClient;

  constructor(auth: AuthClient) { this.auth = auth; }

  async list(): Promise<ModelConfigSummary[]> {
    const value = await this.auth.authenticatedRequest("/api/model-configs");
    if (!Array.isArray(value)) throw new Error("模型配置服务返回了无效列表。");
    const models = value.map(summary);
    if (new Set(models.map(model => model.id)).size !== models.length) throw new Error("模型配置服务返回了重复标识。");
    return models;
  }

  async get(id: string): Promise<ModelConfig> {
    const value = await this.auth.authenticatedRequest(`/api/model-configs/${encodeURIComponent(id)}`);
    const model = summary(value);
    if (model.id !== id) throw new Error("模型配置服务返回了错误的配置。");
    try { return { id, ...normalizeModelConfigInput(value) }; }
    catch { throw new Error("模型配置服务返回了无效详情。"); }
  }

  async create(input: ModelConfigInput): Promise<ModelConfigSummary> {
    return summary(await this.auth.authenticatedRequest("/api/model-configs", {
      method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(input),
    }));
  }

  async update(id: string, input: Partial<ModelConfigInput>): Promise<ModelConfigSummary> {
    const model = summary(await this.auth.authenticatedRequest(`/api/model-configs/${encodeURIComponent(id)}`, {
      method: "PATCH", headers: { "Content-Type": "application/json" }, body: JSON.stringify(input),
    }));
    if (model.id !== id) throw new Error("模型配置服务返回了错误的配置。");
    return model;
  }

  async remove(id: string): Promise<void> {
    await this.auth.authenticatedRequest(`/api/model-configs/${encodeURIComponent(id)}`, { method: "DELETE" });
  }
}
