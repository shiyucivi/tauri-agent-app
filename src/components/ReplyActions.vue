<script setup lang="ts">
import { computed } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";

const props = defineProps<{
  answerModel?: string;
  models: string[];
  model: string;
  disabled: boolean;
}>();
const emit = defineEmits<{ retry: [model: string] }>();
const action = computed(() => props.answerModel ? "重新生成" : "重试");
const choices = computed(() => props.models.map((model) => ({
  label: model,
  onSelect: () => emit("retry", model),
})));
</script>

<template>
  <div class="mt-2 flex flex-wrap items-center gap-x-2 gap-y-1 text-xs text-muted" aria-label="回答操作">
    <span v-if="answerModel">{{ answerModel }}</span>
    <div class="inline-flex items-center">
      <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-refresh-cw"
        :title="`使用 ${model} ${action}`" :disabled="disabled" @click="emit('retry', model)">
        {{ action }}
      </UButton>
      <UDropdownMenu :items="choices" :content="{ side: 'top', align: 'end' }">
        <UButton color="neutral" variant="ghost" size="xs" icon="i-lucide-chevron-down"
          :aria-label="`选择模型并${action}`" :title="`选择模型并${action}`" :disabled="disabled" />
      </UDropdownMenu>
    </div>
  </div>
</template>
