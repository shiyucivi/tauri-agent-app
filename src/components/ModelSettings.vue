<script setup lang="ts">
import { nextTick, onMounted, ref } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UInput from "@nuxt/ui/components/Input.vue";
import {
  normalizeModelConfig,
  saveModelSettings,
  type ModelConfig,
  type ModelSettings,
} from "../model-settings";

const props = defineProps<{ settings: ModelSettings }>();
const emit = defineEmits<{ "update:settings": [settings: ModelSettings] }>();
const nameInput = ref<{ inputRef: HTMLInputElement | null } | null>(null);
const editingId = ref<string | null>(null);
const draft = ref({ name: "", model: "", baseUrl: "", apiKey: "" });
const error = ref("");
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
  status.value = "";
  nextTick(() => nameInput.value?.inputRef?.focus());
}

function persist(settings: ModelSettings) {
  try {
    const saved = saveModelSettings(settings);
    emit("update:settings", saved);
    error.value = "";
    return saved;
  } catch {
    error.value = "保存失败，请检查本地存储空间或权限后重试。";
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
  })) {
    editingId.value = model.id;
    Object.assign(draft.value, model);
    status.value = "已保存到本地。";
  }
}

function remove() {
  if (!editingId.value || !window.confirm("确定删除此模型配置吗？")) return;
  const models = props.settings.models.filter((model) => model.id !== editingId.value);
  const saved = persist({ models, selectedModelId: props.settings.selectedModelId });
  if (saved) {
    editModel(saved.models.find((model) => model.id === saved.selectedModelId));
    status.value = "模型配置已删除。";
  }
}

onMounted(() => editModel(
  props.settings.models.find((model) => model.id === props.settings.selectedModelId)
    ?? props.settings.models[0],
));
</script>

<template>
  <div class="grid min-w-0 overflow-hidden rounded-2xl border border-default bg-default md:grid-cols-[9rem_minmax(0,1fr)]">
    <aside class="max-h-40 space-y-1 overflow-y-auto border-b border-default bg-muted/30 p-3 md:max-h-none md:border-e md:border-b-0" aria-label="已配置的模型">
      <UButton color="neutral" variant="outline" icon="i-lucide-plus" block class="mb-3" @click="editModel()">
        添加模型
      </UButton>
      <p v-if="settings.models.length === 0" class="py-2 text-center text-xs text-muted">尚未配置模型</p>
      <UButton
        v-for="model in settings.models"
        :key="model.id"
        color="neutral"
        :variant="model.id === editingId ? 'soft' : 'ghost'"
        :aria-pressed="model.id === editingId"
        :title="model.name"
        class="w-full justify-start p-3 text-start"
        @click="editModel(model)"
      >
        <span class="block min-w-0">
          <span class="block truncate">{{ model.name }}</span>
          <span class="mt-1 block truncate text-xs text-muted">{{ model.model }}</span>
        </span>
      </UButton>
    </aside>
    <form class="flex min-w-0 flex-col gap-4 p-4 lg:p-5" @submit.prevent="save" @input="error = ''; status = ''">
      <UFormField label="配置名称" name="name" required>
        <UInput ref="nameInput" v-model="draft.name" required placeholder="例如：我的模型" autocomplete="off" class="w-full" />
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
      <p v-if="status" class="text-xs leading-5 text-success" role="status">{{ status }}</p>
      <div class="flex flex-wrap items-center justify-between gap-3">
        <UButton v-if="editingId" color="error" variant="ghost" @click="remove">删除模型</UButton>
        <UButton type="submit" color="neutral" class="ms-auto">保存配置</UButton>
      </div>
    </form>
  </div>
</template>
