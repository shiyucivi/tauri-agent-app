<script setup lang="ts">
import { ref } from "vue";
import { listRuns, type RunInfo } from "../api/tauri/runs";
import RunAttempt from "./RunAttempt.vue";

const props = defineProps<{
  connectionId: string; exchangeId: string; displayedRunId: string; duration: string;
}>();
const expanded = ref(false);
const runs = ref<RunInfo[]>();
const loading = ref(false);
const error = ref("");

async function load() {
  if (runs.value || loading.value) return;
  loading.value = true;
  error.value = "";
  try {
    runs.value = await listRuns(props.connectionId, props.exchangeId);
  } catch (e) {
    error.value = typeof e === "string" ? e : "读取执行历史失败。";
  } finally {
    loading.value = false;
  }
}

function toggle() {
  expanded.value = !expanded.value;
  if (expanded.value) void load();
}
</script>

<template>
  <div class="mt-1 text-xs leading-5 text-muted tabular-nums" data-run-history>
    <div class="flex flex-wrap items-center gap-x-3">
      <span>{{ duration }}</span>
      <button type="button" class="inline-flex cursor-pointer items-center gap-1 rounded py-1 hover:text-default"
        :aria-expanded="expanded" @click="toggle">
        <span aria-hidden="true" class="i-lucide-history size-3.5" />
        执行历史
        <span aria-hidden="true" class="i-lucide-chevron-down size-3.5" :class="{ 'rotate-180': expanded }" />
      </button>
    </div>
    <div v-if="runs || loading || error" v-show="expanded" class="my-2 rounded-lg border border-default bg-muted/30">
      <p v-if="loading" class="px-3 py-2" role="status">正在读取执行历史…</p>
      <div v-else-if="error" class="px-3 py-2">
        <span role="alert" class="text-error">{{ error }}</span>
        <button type="button" class="ms-2 cursor-pointer text-default underline" @click="load">重新读取</button>
      </div>
      <p v-else-if="!runs?.length" class="px-3 py-2">暂无执行记录</p>
      <ol v-else class="divide-y divide-default">
        <RunAttempt v-for="run in runs" :key="run.runId" :run="run" :connection-id="connectionId"
          :exchange-id="exchangeId" :displayed="run.runId === displayedRunId" />
      </ol>
    </div>
  </div>
</template>
