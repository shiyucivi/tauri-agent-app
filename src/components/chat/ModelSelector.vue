<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import USelect from "@nuxt/ui/components/Select.vue";
import type { ModelConfig } from "../../utils/model-settings";

const props = defineProps<{ models: ModelConfig[]; selectedModelId: string }>();
const emit = defineEmits<{ select: [id: string] }>();
const items = computed(() => props.models.map(({ id, name }) => ({ value: id, label: name })));
const selectedId = ref(props.selectedModelId || undefined);

watch(() => props.selectedModelId, (id) => { selectedId.value = id || undefined; });

async function onSelect(id: string | undefined) {
  if (!id) return;
  selectedId.value = id;
  emit("select", id);
  await nextTick();
  // Restore the persisted value if saving the selection failed.
  selectedId.value = props.selectedModelId || undefined;
}
</script>

<template>
  <USelect
    aria-label="选择模型"
    :model-value="selectedId"
    :items="items"
    :disabled="models.length === 0"
    :content="{ side: 'top', align: 'start', sideOffset: 8 }"
    placeholder="暂无模型"
    color="neutral"
    variant="soft"
    class="min-w-0 max-w-[65%] sm:max-w-64"
    @update:model-value="onSelect"
  />
</template>
