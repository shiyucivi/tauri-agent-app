<script setup lang="ts">
import { ref } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import {
  normalizeModelConfig,
  saveModelSettings,
  type ModelConfig,
  type ModelSettings,
} from "../../utils/model-settings";

const props = defineProps<{ settings: ModelSettings }>();
const emit = defineEmits<{ "update:settings": [settings: ModelSettings] }>();
const dialogOpen = ref(false);
const editingId = ref<string | null>(null);
const draft = ref({ name: "", model: "", baseUrl: "", apiKey: "" });
const error = ref("");
const listError = ref("");
const status = ref("");

function editModel(model?: ModelConfig) {
  editingId.value = model?.id ?? null;
  Object.assign(draft.value, {
    name: model?.name ?? "",
    model: model?.model ?? "",
    baseUrl: model?.baseUrl ?? "https://api.openai.com/v1",
    apiKey: model?.apiKey ?? "",
  });
  error.value = "";
  listError.value = "";
  status.value = "";
  dialogOpen.value = true;
}

function persist(settings: ModelSettings, fromDialog = false) {
  try {
    const saved = saveModelSettings(settings);
    emit("update:settings", saved);
    listError.value = "";
    error.value = "";
    return saved;
  } catch {
    (fromDialog ? error : listError).value = "保存失败，请检查本地存储空间或权限后重试。";
    status.value = "";
    return null;
  }
}

function save() {
  let model: ModelConfig;
  try {
    model = normalizeModelConfig({ ...draft.value, id: editingId.value ?? crypto.randomUUID() });
  } catch (cause) {
    error.value = cause instanceof Error ? cause.message : "请检查模型配置。";
    status.value = "";
    return;
  }
  const models = editingId.value
    ? props.settings.models.map((item) => item.id === editingId.value ? model : item)
    : [...props.settings.models, model];
  if (persist({
    models,
    selectedModelId: props.settings.selectedModelId || model.id,
  }, true)) {
    dialogOpen.value = false;
    status.value = "已保存到本地。";
  }
}

function remove(model: ModelConfig) {
  if (!window.confirm(`确定删除模型配置“${model.name}”吗？`)) return;
  const models = props.settings.models.filter((item) => item.id !== model.id);
  const saved = persist({ models, selectedModelId: props.settings.selectedModelId });
  if (saved) {
    status.value = "模型配置已删除。";
  }
}

</script>

<template>
  <section class="min-w-0 overflow-hidden rounded-2xl border border-default bg-default" aria-labelledby="configured-models-title">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-default p-4 lg:p-5">
      <h3 id="configured-models-title" class="text-sm font-medium">已配置的模型 API（{{ settings.models.length }}）</h3>
      <UButton color="neutral" icon="i-lucide-plus" aria-haspopup="dialog" @click="editModel()">
        新增模型
      </UButton>
    </header>
    <div v-if="settings.models.length === 0" class="px-4 py-12 text-center">
      <p class="text-sm font-medium">尚未配置模型 API</p>
      <p class="mt-2 text-xs text-muted">点击“新增模型”添加 API 配置。</p>
    </div>
    <ul v-else class="divide-y divide-default" aria-label="已配置的模型 API">
      <li v-for="model in settings.models" :key="model.id" class="flex min-w-0 flex-col gap-4 p-4 sm:flex-row sm:items-center lg:p-5">
        <div class="min-w-0 flex-1">
          <div class="flex flex-wrap items-center gap-2">
            <h4 class="text-sm font-medium wrap-anywhere">{{ model.name }}</h4>
            <span v-if="model.id === settings.selectedModelId" class="rounded-md bg-elevated px-2 py-0.5 text-xs text-muted">当前使用</span>
          </div>
          <p class="mt-1 text-xs leading-5 text-muted wrap-anywhere">模型 ID：{{ model.model }}</p>
          <p class="mt-1 text-xs leading-5 text-muted wrap-anywhere">API 地址：{{ model.baseUrl }}</p>
        </div>
        <div class="flex shrink-0 items-center gap-2">
          <UButton color="neutral" variant="outline" icon="i-lucide-pencil" :aria-label="`编辑 ${model.name}`" aria-haspopup="dialog" @click="editModel(model)">编辑</UButton>
          <UButton color="error" variant="ghost" icon="i-lucide-trash-2" :aria-label="`删除 ${model.name}`" @click="remove(model)">删除</UButton>
        </div>
      </li>
    </ul>
    <div v-if="listError || status" class="border-t border-default px-4 py-3 lg:px-5">
      <p v-if="listError" class="text-xs leading-5 text-error" role="alert">{{ listError }}</p>
      <p v-else class="text-xs leading-5 text-success" role="status">{{ status }}</p>
    </div>
  </section>

  <UModal
    v-model:open="dialogOpen"
    :title="editingId ? '编辑模型' : '新增模型'"
    description="配置模型名称、模型 ID 及 API 连接信息。"
    :ui="{ content: 'sm:max-w-lg' }"
  >
    <template #body>
      <form id="model-config-form" class="flex min-w-0 flex-col gap-4" @submit.prevent="save" @input="error = ''">
        <UFormField label="配置名称" name="name" required>
          <UInput v-model="draft.name" required placeholder="例如：我的模型" autocomplete="off" class="w-full" />
        </UFormField>
        <UFormField label="模型 ID" name="model" required>
          <UInput v-model="draft.model" required placeholder="填写服务商提供的模型 ID" autocomplete="off" spellcheck="false" class="w-full" />
        </UFormField>
        <UFormField label="API 地址" name="baseUrl" description="OpenAI 兼容接口的根地址，例如 https://api.openai.com/v1。" required>
          <UInput v-model="draft.baseUrl" required type="url" placeholder="https://api.openai.com/v1" autocomplete="off" spellcheck="false" class="w-full" />
        </UFormField>
        <UFormField label="API Key" name="apiKey">
          <UInput v-model="draft.apiKey" type="password" placeholder="本地服务无需密钥时可留空" autocomplete="off" spellcheck="false" class="w-full" />
        </UFormField>
        <p class="text-xs leading-5 text-muted">配置仅保存在此设备，API Key 将以明文存入本地缓存。</p>
        <p v-if="error" class="text-xs leading-5 text-error" role="alert">{{ error }}</p>
      </form>
    </template>
    <template #footer>
      <div class="flex w-full justify-end gap-3">
        <UButton color="neutral" variant="outline" @click="dialogOpen = false">取消</UButton>
        <UButton type="submit" form="model-config-form" color="neutral">保存配置</UButton>
      </div>
    </template>
  </UModal>
</template>
