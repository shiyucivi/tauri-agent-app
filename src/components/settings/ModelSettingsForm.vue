<script setup lang="ts">
import { computed, onBeforeUnmount, ref, watch } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import UModal from "@nuxt/ui/components/Modal.vue";
import UCheckbox from "@nuxt/ui/components/Checkbox.vue";
import type { ModelConfigsClient } from "../../api/model-configs";
import {
  normalizeModelConfigInput,
  type ModelConfigSummary,
  type ModelSettings,
} from "../../utils/model-settings";

const props = defineProps<{ settings: ModelSettings; client: ModelConfigsClient; loading: boolean; loadError: string }>();
const emit = defineEmits<{ "update:settings": [settings: ModelSettings]; reload: []; busy: [value: boolean] }>();
const dialogOpen = ref(false);
const editingId = ref<string | null>(null);
const draft = ref({ name: "", model: "", baseUrl: "", apiKey: "" });
const error = ref("");
const listError = ref("");
const status = ref("");
const pending = ref(false);
watch(pending, value => emit("busy", value), { flush: "sync" });
const clearApiKey = ref(false);
const editingHasKey = ref(false);
const disabled = computed(() => pending.value || props.loading || !!props.loadError);
let active = true;
onBeforeUnmount(() => { active = false; draft.value.apiKey = ""; });
watch(dialogOpen, (open) => { if (!open) draft.value.apiKey = ""; });

function editModel(model?: ModelConfigSummary) {
  if (disabled.value) return;
  editingId.value = model?.id ?? null;
  editingHasKey.value = model?.hasApiKey ?? false;
  clearApiKey.value = false;
  Object.assign(draft.value, {
    name: model?.name ?? "",
    model: model?.model ?? "",
    baseUrl: model?.baseUrl ?? "https://api.openai.com/v1",
    apiKey: "",
  });
  error.value = "";
  listError.value = "";
  status.value = "";
  dialogOpen.value = true;
}

async function save() {
  if (disabled.value) return;
  pending.value = true;
  error.value = "";
  status.value = "";
  try {
    const input = normalizeModelConfigInput({ ...draft.value, apiKey: clearApiKey.value ? "" : draft.value.apiKey });
    const { apiKey, ...fields } = input;
    const model = editingId.value
      ? await props.client.update(editingId.value, {
        ...fields, ...(clearApiKey.value || apiKey ? { apiKey } : {}),
      })
      : await props.client.create(input);
    if (!active) return;
    const models = editingId.value
      ? props.settings.models.map(item => item.id === editingId.value ? model : item)
      : [...props.settings.models, model];
    emit("update:settings", { models, selectedModelId: props.settings.selectedModelId || model.id });
    listError.value = "";
    dialogOpen.value = false;
    draft.value.apiKey = "";
    status.value = "已保存到账号。";
  } catch (cause) {
    if (active) error.value = cause instanceof Error ? cause.message : "保存失败，请稍后重试。";
  } finally { if (active) pending.value = false; }
}

async function remove(model: ModelConfigSummary) {
  if (disabled.value) return;
  if (!window.confirm(`确定删除模型配置“${model.name}”吗？`)) return;
  pending.value = true;
  listError.value = "";
  status.value = "";
  try {
    await props.client.remove(model.id);
    if (!active) return;
    emit("update:settings", { models: props.settings.models.filter(item => item.id !== model.id), selectedModelId: props.settings.selectedModelId });
    status.value = "模型配置已删除。";
  } catch (cause) {
    if (active) listError.value = cause instanceof Error ? cause.message : "删除失败，请稍后重试。";
  } finally { if (active) pending.value = false; }
}

</script>

<template>
  <section class="min-w-0 overflow-hidden rounded-2xl border border-default bg-default" aria-labelledby="configured-models-title">
    <header class="flex flex-wrap items-center justify-between gap-3 border-b border-default p-4 lg:p-5">
      <h3 id="configured-models-title" class="text-sm font-medium">已配置的模型 API（{{ settings.models.length }}）</h3>
      <UButton color="neutral" icon="i-lucide-plus" aria-haspopup="dialog" :disabled="disabled" @click="editModel()">
        新增模型
      </UButton>
    </header>
    <p v-if="loading" class="px-4 py-12 text-center text-sm text-muted" role="status">正在加载模型配置…</p>
    <div v-else-if="loadError" class="flex flex-col items-center gap-3 px-4 py-12 text-center">
      <p class="text-sm text-error" role="alert">{{ loadError }}</p>
      <UButton color="neutral" variant="outline" @click="emit('reload')">重试</UButton>
    </div>
    <div v-else-if="settings.models.length === 0" class="px-4 py-12 text-center">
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
          <UButton color="neutral" variant="outline" icon="i-lucide-pencil" :aria-label="`编辑 ${model.name}`" aria-haspopup="dialog" :disabled="disabled" @click="editModel(model)">编辑</UButton>
          <UButton color="error" variant="ghost" icon="i-lucide-trash-2" :aria-label="`删除 ${model.name}`" :disabled="disabled" @click="remove(model)">删除</UButton>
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
    :dismissible="!pending"
    :close="{ disabled: pending }"
    :title="editingId ? '编辑模型' : '新增模型'"
    description="配置模型名称、模型 ID 及 API 连接信息。"
    :ui="{ content: 'sm:max-w-lg' }"
  >
    <template #body>
      <form id="model-config-form" class="flex min-w-0 flex-col gap-4" @submit.prevent="save" @input="error = ''">
        <fieldset :disabled="pending" class="contents">
          <UFormField label="配置名称" name="name" required>
            <UInput v-model="draft.name" required placeholder="例如：我的模型" autocomplete="off" class="w-full" />
          </UFormField>
          <UFormField label="模型 ID" name="model" required>
            <UInput v-model="draft.model" required placeholder="填写服务商提供的模型 ID" autocomplete="off" spellcheck="false" class="w-full" />
          </UFormField>
          <UFormField label="API 地址" name="baseUrl" description="支持 Responses API 的接口根地址，例如 https://api.openai.com/v1。" required>
            <UInput v-model="draft.baseUrl" required type="url" placeholder="https://api.openai.com/v1" autocomplete="off" spellcheck="false" class="w-full" />
          </UFormField>
          <UFormField label="API Key" name="apiKey" :description="editingId ? '留空保留现有密钥；填写新值则替换。' : undefined">
            <UInput v-model="draft.apiKey" type="password" :disabled="clearApiKey" :placeholder="editingId ? '留空保留现有密钥' : '本地服务无需密钥时可留空'" autocomplete="off" spellcheck="false" class="w-full" />
          </UFormField>
          <UCheckbox v-if="editingId && editingHasKey" v-model="clearApiKey" label="清除已保存的 API Key" />
          <p class="text-xs leading-5 text-muted">配置保存到当前账号，API Key 加密保存。</p>
        </fieldset>
        <p v-if="error" class="text-xs leading-5 text-error" role="alert">{{ error }}</p>
      </form>
    </template>
    <template #footer>
      <div class="flex w-full justify-end gap-3">
        <UButton color="neutral" variant="outline" :disabled="pending" @click="dialogOpen = false">取消</UButton>
        <UButton type="submit" form="model-config-form" color="neutral" :loading="pending">保存配置</UButton>
      </div>
    </template>
  </UModal>
</template>
