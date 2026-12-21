<script setup lang="ts">
import { computed } from "vue";
import type { RoundMetrics } from "../api/agent";

const props = defineProps<{ rounds: { number: number; metrics?: RoundMetrics }[] }>();
const completed = computed(() => props.rounds.filter((round) => round.metrics));
const latest = computed(() => completed.value[completed.value.length - 1]?.metrics?.context);
const totals = computed(() => {
  const sum = { input: 0, output: 0, total: 0, reported: 0 };
  for (const round of completed.value) {
    const usage = round.metrics?.usage;
    if (!usage) continue;
    sum.reported++;
    sum.input += usage.inputTokens;
    sum.output += usage.outputTokens;
    sum.total += usage.totalTokens;
  }
  return sum;
});
const format = (n: number) => n.toLocaleString("zh-CN");
</script>

<template>
  <div v-if="totals.reported || latest" class="mt-2 text-xs leading-5 text-muted tabular-nums">
    <details>
      <summary class="w-fit cursor-pointer rounded hover:text-default">
        <template v-if="totals.reported">
          {{ format(totals.total) }} Token · 输入 {{ format(totals.input) }} · 输出 {{ format(totals.output) }}
          <span v-if="totals.reported < completed.length">（仅 {{ totals.reported }}/{{ completed.length }} 轮已上报）</span>
        </template>
        <template v-else>Token 用量未上报</template>
      </summary>
      <ul class="mt-1 space-y-1 border-s border-default ps-3">
        <li v-for="{ number, metrics } in completed" :key="number">
          第 {{ number }} 轮 ·
          <template v-if="metrics?.usage">输入 {{ format(metrics.usage.inputTokens) }} · 输出 {{ format(metrics.usage.outputTokens) }}</template>
          <template v-else>未上报用量</template>
          <div v-if="metrics?.context">
            预估输入 {{ format(metrics.context.estimatedInputTokens) }} / {{ format(metrics.context.inputBudget) }} Token
          </div>
        </li>
      </ul>
    </details>
    <div v-if="latest?.omittedExchanges">本轮已省略最早的 {{ latest.omittedExchanges }} 组问答</div>
  </div>
</template>
