<script setup lang="ts">
import { toolLabels, type Round } from "../state/reply";

defineProps<{ rounds: Round[]; replay?: boolean }>();
</script>

<template>
  <div v-for="round in rounds" :key="round.number" :data-round="round.number">
    <p v-if="replay" class="mt-2 text-xs font-medium text-muted">第 {{ round.number }} 轮</p>
    <p v-if="round.content" class="text-sm leading-7 whitespace-pre-wrap wrap-anywhere">{{ round.content }}</p>
    <div
      v-for="tool in round.tools"
      :key="tool.callId"
      class="my-2 w-fit max-w-full overflow-hidden rounded-lg border border-default text-xs text-muted"
      :data-tool="tool.name"
    >
      <div class="flex flex-wrap items-center gap-2 px-2.5 py-1.5">
        <span v-if="!replay && (tool.status === 'generating' || tool.status === 'running')" aria-hidden="true" class="i-lucide-loader-circle size-4 shrink-0 motion-safe:animate-spin" />
        <span v-else-if="tool.status === 'ready'" aria-hidden="true" class="i-lucide-clock size-4 shrink-0" />
        <span v-else aria-hidden="true" class="size-4 shrink-0" :class="tool.name === 'calculator' ? 'i-lucide-calculator' : 'i-lucide-wrench'" />
        <span class="min-w-0 wrap-anywhere">{{ tool.name }}</span>
        <span class="ms-auto" :class="{ 'text-error': tool.status === 'failed', 'text-success': tool.status === 'succeeded' }">
          {{ replay && tool.status === "running" ? "待加载后续记录" : toolLabels[tool.status] }}
        </span>
      </div>
      <div v-if="tool.parameters" class="flex flex-wrap items-baseline gap-x-3 gap-y-1 border-t border-default bg-muted/40 px-2.5 py-2">
        <span>{{ tool.parameters.preview ? "参数预览" : "调用参数" }}</span>
        <dl class="flex min-w-0 flex-wrap gap-x-3 gap-y-1 font-mono">
          <div v-for="(value, key) in tool.parameters.values" :key="key" class="min-w-0 wrap-anywhere">
            <dt class="inline">{{ key }} = </dt><dd class="inline text-default">{{ value }}</dd>
          </div>
        </dl>
      </div>
    </div>
  </div>
</template>
