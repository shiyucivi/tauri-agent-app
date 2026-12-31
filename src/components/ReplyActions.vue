<script setup lang="ts">
import { computed } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";
import type { AnswerVersion } from "../api/tauri/history";

const props = defineProps<{
  versions: AnswerVersion[];
  runId: string;
  models: string[];
  model: string;
  disabled: boolean;
  selecting: boolean;
}>();
const emit = defineEmits<{ retry: [model: string]; select: [runId: string] }>();
const index = computed(() => props.versions.findIndex((v) => v.runId === props.runId));
const action = computed(() => index.value < 0 ? "重试" : "重新生成");
const choices = computed(() => props.models.map((model) => ({
  label: model,
  onSelect: () => emit("retry", model),
})));

function move(step: number) {
  const next = props.versions[index.value + step];
  if (next) emit("select", next.runId);
}
</script>

<template>
  <div class="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted" aria-label="回答操作">
    <div v-if="versions.length > 1" class="inline-flex items-center gap-1">
      <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-chevron-left"
        aria-label="上一个版本" :disabled="disabled || index <= 0" @click="move(-1)" />
      <span class="tabular-nums" aria-live="polite">{{ index + 1 }} / {{ versions.length }}</span>
      <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-chevron-right"
        aria-label="下一个版本" :disabled="disabled || index >= versions.length - 1" @click="move(1)" />
    </div>
    <span v-if="index >= 0">{{ versions[index]?.model }}</span>
    <div class="inline-flex items-center">
      <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-refresh-cw"
        :title="`使用 ${model} ${action}`" :disabled="disabled" :loading="selecting" @click="emit('retry', model)">
        {{ action }}
      </UButton>
      <UDropdownMenu :items="choices" :content="{ side: 'top', align: 'end' }">
        <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-chevron-down"
          :aria-label="`选择模型并${action}`" :title="`选择模型并${action}`" :disabled="disabled" />
      </UDropdownMenu>
    </div>
  </div>
</template>
