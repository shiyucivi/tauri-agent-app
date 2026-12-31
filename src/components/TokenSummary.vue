<script setup lang="ts">
import { computed } from "vue";
import { collectUsage, formatUsage } from "../state/runMetrics";
import type { RoundMetrics } from "../api/tauri/agent";

const props = defineProps<{ rounds: { number: number; metrics?: RoundMetrics }[]; finished?: boolean }>();
const completed = computed(() => props.rounds.filter((round) => round.metrics));
const latest = computed(() => completed.value[completed.value.length - 1]?.metrics?.context);
const skipped = computed(() => (latest.value?.omittedExchanges ?? 0) - (latest.value?.summarizedExchanges ?? 0));
const usage = computed(() => collectUsage(completed.value));
const totals = computed(() => formatUsage({
  rounds: props.finished ? props.rounds.length : completed.value.length,
  usage: usage.value,
}));
const format = (n?: number) => n == null ? "未上报" : n.toLocaleString("zh-CN");
</script>

<template>
  <div v-if="usage.reportedRounds || usage.summaryUsage?.reported || latest" class="mt-2 text-xs leading-5 text-muted tabular-nums">
    <details>
      <summary class="w-fit cursor-pointer rounded hover:text-default">{{ totals }}</summary>
      <ul class="mt-1 space-y-1 border-s border-default ps-3">
        <li v-for="{ number, metrics } in completed" :key="number">
          第 {{ number }} 轮 ·
          <template v-if="metrics?.usage">输入 {{ format(metrics.usage.inputTokens) }} · 输出 {{ format(metrics.usage.outputTokens) }}</template>
          <template v-else>未上报用量</template>
          <div v-if="metrics?.context">
            预估输入 {{ format(metrics.context.estimatedInputTokens) }} / {{ format(metrics.context.inputBudget) }} Token
            <span v-if="metrics.context.summaryTokens">（含摘要 {{ format(metrics.context.summaryTokens) }} Token）</span>
          </div>
          <div v-if="metrics?.context?.summaryUsage?.requests">
            生成摘要 · {{ metrics.context.summaryUsage.requests }} 次请求 ·
            <template v-if="metrics.context.summaryUsage.reported">
              输入 {{ format(metrics.context.summaryUsage.tokens?.inputTokens) }} · 输出 {{ format(metrics.context.summaryUsage.tokens?.outputTokens) }}
            </template>
            <template v-else>未上报用量</template>
          </div>
        </li>
      </ul>
    </details>
    <div v-if="latest?.summarizedExchanges">
      本轮摘要覆盖 {{ latest.summarizedExchanges }} 组旧问答<span v-if="skipped">，另省略 {{ skipped }} 组</span>
    </div>
    <div v-else-if="skipped">本轮已省略最早的 {{ skipped }} 组问答</div>
  </div>
  <div v-else-if="finished" class="mt-2 text-xs leading-5 text-muted">Token 用量未上报</div>
</template>
