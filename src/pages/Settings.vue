<script setup lang="ts">
import UButton from "@nuxt/ui/components/Button.vue";
import ModelSettingsForm from "../components/settings/ModelSettingsForm.vue";
import type { ModelSettings } from "../utils/model-settings";

defineProps<{ settings: ModelSettings }>();
const emit = defineEmits<{
  "update:settings": [settings: ModelSettings];
  back: [];
}>();
</script>

<template>
  <div class="grid h-full grid-cols-[8rem_minmax(0,1fr)] sm:grid-cols-[14rem_minmax(0,1fr)]">
    <aside class="min-w-0 border-e border-default bg-muted/40 px-2 py-5 sm:px-3" aria-label="设置侧边栏">
      <UButton color="neutral" variant="ghost" icon="i-lucide-arrow-left" class="px-2" @click="emit('back')">
        返回对话
      </UButton>
      <h1 class="mx-3 mt-6 mb-4 text-xl font-semibold">设置</h1>
      <nav aria-label="设置功能菜单">
        <UButton
          color="neutral"
          variant="soft"
          icon="i-lucide-bot"
          aria-current="page"
          class="w-full justify-start rounded-xl py-3"
        >
          模型配置
        </UButton>
      </nav>
    </aside>
    <main class="min-h-0 min-w-0 overflow-y-auto px-3 py-6 sm:p-7" aria-labelledby="model-settings-title">
      <div class="mx-auto max-w-4xl">
        <header class="mb-6">
          <h2 id="model-settings-title" class="text-xl font-semibold">模型配置</h2>
        </header>
        <ModelSettingsForm
          :settings="settings"
          @update:settings="emit('update:settings', $event)"
        />
      </div>
    </main>
  </div>
</template>
