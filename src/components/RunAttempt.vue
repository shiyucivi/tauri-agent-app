<script setup lang="ts">
import { computed, ref } from "vue";
import { failureMessage, type AgentProgress } from "../api/tauri/agent";
import { loadRun, loadRunEvents, type RunInfo } from "../api/tauri/runs";
import { closePendingTools, updateReply, type Round } from "../state/reply";
import { formatDuration, formatUsage } from "../state/runMetrics";
import ReplyRounds from "./ReplyRounds.vue";
import TokenSummary from "./TokenSummary.vue";

const props = defineProps<{ connectionId: string; exchangeId: string; run: RunInfo; displayed: boolean }>();
const labels = { succeeded: "成功", failed: "失败", cancelled: "已停止" };
const expanded = ref(false);
const loading = ref(false);
const error = ref("");
const answer = ref<string | null>(null);
const events = ref<AgentProgress[]>([]);
const cursor = ref<number | null>(0);
const started = computed(() => props.run.metrics.startedAt && new Date(props.run.metrics.startedAt).toLocaleString("zh-CN"));

// Each attempt owns its pages. A late response can only update that attempt.
const replay = computed(() => {
  const state = { rounds: [] as Round[], waiting: false, cancelled: props.run.status === "cancelled" };
  try {
    for (const event of events.value) updateReply(state, event);
    if (cursor.value === null) closePendingTools(state);
    return state.rounds;
  } catch {
    return null;
  }
});

async function loadPage() {
  if (loading.value || cursor.value === null) return;
  loading.value = true;
  error.value = "";
  try {
    const id = props.run.runId;
    // The current answer is already visible. Only fetch another version's text.
    if (!props.displayed && props.run.status === "succeeded" && answer.value === null) {
      const detail = await loadRun(props.connectionId, id);
      if (detail.exchangeId !== props.exchangeId || detail.runId !== id) throw new Error();
      answer.value = detail.assistant;
    }
    const page = await loadRunEvents(props.connectionId, id, cursor.value);
    if (page.runId !== id || page.events.some(e => e.runId !== id)
        || (page.nextCursor !== null && page.nextCursor <= cursor.value)) throw new Error();
    events.value.push(...page.events);
    cursor.value = page.nextCursor;
  } catch (e) {
    error.value = typeof e === "string" ? e : "读取执行过程失败。";
  } finally {
    loading.value = false;
  }
}

function toggle() {
  expanded.value = !expanded.value;
  if (expanded.value && cursor.value === 0) void loadPage();
}
</script>

<template>
  <li class="min-w-0 wrap-anywhere" :data-attempt="run.attempt">
    <button type="button" class="block w-full cursor-pointer rounded-lg px-3 py-2 text-start hover:bg-elevated"
      :aria-label="`第 ${run.attempt} 次执行，${run.model}，${labels[run.status]}`" :aria-expanded="expanded" @click="toggle">
      <span class="flex flex-wrap items-center gap-x-2">
        <span class="font-medium text-default">第 {{ run.attempt }} 次 · {{ run.model }}</span>
        <span :class="{ 'text-error': run.status === 'failed', 'text-success': run.status === 'succeeded' }">{{ labels[run.status] }}</span>
        <span v-if="run.selected" class="text-primary">已选用</span>
        <span aria-hidden="true" class="i-lucide-chevron-down ms-auto size-3.5" :class="{ 'rotate-180': expanded }" />
      </span>
      <span v-if="started" class="block">{{ started }}</span>
      <span class="block">
        {{ formatDuration(run.metrics.durationMs) }}
        <template v-if="run.metrics.rounds != null"> · {{ run.metrics.rounds }} 轮</template>
        <template v-if="run.metrics.toolCalls != null"> · {{ run.metrics.toolCalls }} 次工具调用</template>
      </span>
      <span class="block">{{ formatUsage(run.metrics) }}</span>
    </button>
    <div v-if="expanded" class="border-t border-default px-3 py-2">
      <p v-if="run.errorCode" class="text-error">{{ failureMessage(run.errorCode) }}</p>
      <div v-if="answer" class="mb-2">
        <p class="font-medium">此版本的回答</p>
        <p class="text-sm leading-6 whitespace-pre-wrap text-default">{{ answer }}</p>
      </div>
      <p v-if="!replay">无法回放此记录的事件。</p>
      <template v-else-if="replay.length">
        <ReplyRounds :rounds="replay" replay />
        <TokenSummary v-if="cursor === null" :rounds="replay" finished />
      </template>
      <p v-else-if="cursor === null">没有可回放的事件</p>
      <p v-if="loading" role="status">正在读取执行过程…</p>
      <p v-else-if="error" role="alert" class="text-error">{{ error }}</p>
      <button v-if="!loading && cursor !== null" type="button" class="cursor-pointer py-1 text-default underline" @click="loadPage">
        {{ error ? "重新读取" : "加载更多事件" }}
      </button>
    </div>
  </li>
</template>
