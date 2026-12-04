import { inject, onBeforeUnmount, onMounted, provide, ref, type InjectionKey, type Ref } from "vue";
import type { AuthClient, AuthUser } from "../api/auth";
import { ModelConfigsClient } from "../api/model-configs";
import { loadSelectedModelId, saveSelectedModelId, type ModelSettings } from "../utils/model-settings";

interface Workspace {
  user: AuthUser;
  client: ModelConfigsClient;
  settings: Ref<ModelSettings>;
  modelsLoading: Ref<boolean>;
  modelsError: Ref<string>;
  storageError: Ref<string>;
  applySettings(value: ModelSettings): void;
  selectModel(id: string): void;
  loadModels(): Promise<void>;
}

const workspaceKey: InjectionKey<Workspace> = Symbol("workspace");

export function provideWorkspace(user: AuthUser, auth: AuthClient) {
  const client = new ModelConfigsClient(auth);
  const settings = ref<ModelSettings>({ models: [], selectedModelId: "" });
  const modelsLoading = ref(true);
  const modelsError = ref("");
  const storageError = ref("");
  let active = true;
  try { settings.value.selectedModelId = loadSelectedModelId(user.id); }
  catch { storageError.value = "无法读取本机模型选择，将使用首个可用模型。"; }
  onMounted(loadModels);
  onBeforeUnmount(() => { active = false; });

  function applySettings(value: ModelSettings) {
    const selectedModelId = value.models.some(model => model.id === value.selectedModelId)
      ? value.selectedModelId : (value.models[0]?.id ?? "");
    settings.value = { models: value.models, selectedModelId };
    try {
      saveSelectedModelId(user.id, selectedModelId);
      storageError.value = "";
    } catch { storageError.value = "模型配置已加载，但无法保存本机模型选择。"; }
  }

  function selectModel(id: string) {
    if (settings.value.models.some(model => model.id === id)) applySettings({ ...settings.value, selectedModelId: id });
  }

  async function loadModels() {
    modelsLoading.value = true;
    modelsError.value = "";
    try {
      const models = await client.list();
      if (active) applySettings({ models, selectedModelId: settings.value.selectedModelId });
    } catch (error) {
      if (active) modelsError.value = error instanceof Error ? error.message : "无法加载模型配置，请重试。";
    } finally { if (active) modelsLoading.value = false; }
  }

  provide(workspaceKey, { user, client, settings, modelsLoading, modelsError, storageError, applySettings, selectModel, loadModels });
}

export function useWorkspace(): Workspace {
  const workspace = inject(workspaceKey);
  if (!workspace) throw new Error("模型配置页面需要登录后的工作区。");
  return workspace;
}
