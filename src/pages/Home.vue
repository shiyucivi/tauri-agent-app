<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, reactive, ref, shallowRef, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import UAvatar from "@nuxt/ui/components/Avatar.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UChatPrompt from "@nuxt/ui/components/ChatPrompt.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";
import UIcon from "@nuxt/ui/components/Icon.vue";
import USelect from "@nuxt/ui/components/Select.vue";
import type { DropdownMenuItem } from "@nuxt/ui";
import { runAgent, type AgentProgress, type RoundMetrics, type ToolArguments } from "../api/tauri/agent";
import {
  connectHistory, createSession, deleteSession, disconnectHistory, openSession, refreshHistory,
} from "../api/tauri/history";
import TokenSummary from "../components/TokenSummary.vue";
import { auth, currentUser, signOut } from "../state/auth";

defineOptions({ name: "Home" });
const user = currentUser.value!;

const models = ["qwen3.8-flash", "qwen3.8-max"];
const toolLabels = {
  generating: "正在准备",
  ready: "等待执行",
  running: "执行中",
  succeeded: "已完成",
  failed: "失败",
  stopped: "已停止",
  skipped: "未执行",
};
const toolStages = {
  toolCallGenerating: "generating",
  toolCallReady: "ready",
  toolCallStarted: "running",
} as const;
type ToolProgress = {
  callId: string;
  name: string;
  status: keyof typeof toolLabels;
  parameters?: { values: ToolArguments; preview: boolean };
};
type Round = { number: number; content: string; tools: ToolProgress[]; metrics?: RoundMetrics };
type Reply = { role: "assistant"; rounds: Round[]; waiting: boolean; cancelled: boolean };
type Message = { role: "user"; content: string } | Reply;
type Conversation = {
  key: number;
  sessionId?: string;
  title: string;
  messages: Message[];
  draft: string;
  model: string;
  error: string;
  response: AbortController | null;
  streaming: boolean;
  stopping: boolean;
  deleting: boolean;
  history: "unopened" | "loading" | "ready" | "failed";
};
let nextKey = 0;
function newConversation(model: string): Conversation {
  return reactive<Conversation>({
    key: ++nextKey, title: "", messages: [], draft: "", model, error: "",
    response: null, streaming: false, stopping: false, deleting: false, history: "ready",
  });
}
const current = shallowRef(newConversation(models[0]!));
const conversations = shallowRef([current.value]);
const messages = computed(() => current.value.messages);
const isSending = computed(() => !!current.value.response);
const confirmDelete = ref<number | null>(null);
const messageList = ref<HTMLElement | null>(null);
const messageInput = ref<{ textareaRef: HTMLTextAreaElement | null } | null>(null);
const userMenuOpen = ref(false);
const connectionId = crypto.randomUUID();
const connecting = ref(false);
const historyError = ref("");
const blocked = computed(() => connecting.value || !!historyError.value || current.value.history !== "ready");
let disposed = false;
let connected = false;

async function renewHistory() {
  if (!connected || disposed || !currentUser.value) return;
  try {
    await refreshHistory(connectionId, auth.historyCredentials().accessToken);
    historyError.value = "";
  } catch {
    historyError.value = "云端对话授权刷新失败，请重试。";
  }
}

watch(currentUser, (updated) => {
  if (updated?.id === user.id) void renewHistory();
});

async function loadHistory() {
  if (!isTauri() || connecting.value) return;
  connecting.value = true;
  historyError.value = "";
  try {
    const credentials = auth.historyCredentials();
    const list = await connectHistory(connectionId, credentials);
    if (disposed) return;
    connected = true;
    if (currentUser.value && credentials.accessToken !== auth.historyCredentials().accessToken) void renewHistory();
    const saved = list.map(({ id, title, model }) => {
      const chat = newConversation(models.includes(model) ? model : models[0]!);
      chat.sessionId = id;
      chat.title = title;
      chat.history = "unopened";
      return chat;
    });
    conversations.value = [...conversations.value, ...saved];
  } catch (error) {
    historyError.value = typeof error === "string" ? error : "加载云端历史对话失败。";
  } finally {
    connecting.value = false;
  }
}

onMounted(loadHistory);
onBeforeUnmount(() => {
  disposed = true;
  for (const chat of conversations.value) {
    chat.response?.abort();
    chat.response = null;
  }
  if (isTauri()) void disconnectHistory(connectionId).catch(() => {});
});
const userMenuItems: DropdownMenuItem[] = [
  { label: "退出登录", icon: "i-lucide-log-out", onSelect: () => { userMenuOpen.value = false; void signOut(); } },
];

async function selectConversation(chat: Conversation) {
  if (chat.deleting) return;
  confirmDelete.value = null;
  current.value = chat;
  if (chat.history === "loading") return;
  if (chat.sessionId && chat.history !== "ready") {
    chat.history = "loading";
    chat.error = "";
    try {
      const saved = await openSession(connectionId, chat.sessionId);
      if (disposed) return;
      const restored: Message[] = [];
      for (const { user, assistant, events } of saved) {
        const reply: Reply = { role: "assistant", rounds: [], waiting: false, cancelled: false };
        try {
          for (const event of events) updateReply(reply, event);
        } catch {
          reply.rounds = [];
        }
        if (!reply.rounds.length) reply.rounds.push({ number: 1, content: "", tools: [] });
        reply.rounds[reply.rounds.length - 1]!.content = assistant;
        reply.waiting = false;
        restored.push({ role: "user", content: user }, reply);
      }
      chat.messages = restored;
      chat.history = "ready";
    } catch (error) {
      chat.history = "failed";
      chat.error = typeof error === "string" ? error : "读取对话失败，请重试。";
    }
  }
  if (current.value !== chat) return;
  void scrollMessages().then(() => messageInput.value?.textareaRef?.focus());
}

function startConversation() {
  const empty = conversations.value.find((chat) => !chat.sessionId && !chat.messages.length && !chat.draft);
  if (empty) return selectConversation(empty);
  const chat = newConversation(current.value.model);
  conversations.value = [chat, ...conversations.value];
  selectConversation(chat);
}

async function removeConversation(chat: Conversation) {
  if (chat.response || chat.deleting || chat.history === "loading") return;
  chat.deleting = true;
  try {
    if (chat.sessionId && !await deleteSession(connectionId, chat.sessionId)) throw new Error();
    conversations.value = conversations.value.filter((item) => item !== chat);
    if (current.value === chat) {
      const next = conversations.value[0];
      if (next) selectConversation(next);
      else startConversation();
    }
  } catch {
    current.value.error = "删除对话失败，请重试。";
  } finally {
    chat.deleting = false;
    confirmDelete.value = null;
  }
}

function closePendingTools(reply: Reply) {
  const round = reply.rounds[reply.rounds.length - 1];
  if (!round) return;
  for (const tool of round.tools) {
    if (tool.status === "generating" || tool.status === "ready") {
      tool.status = reply.cancelled ? "stopped" : "skipped";
    } else if (tool.status === "running") {
      tool.status = reply.cancelled ? "stopped" : "failed";
    }
  }
}

function updateReply(reply: Reply, event: AgentProgress) {
  if (event.type === "runStarted") return;
  if (event.type === "roundStarted") {
    closePendingTools(reply);
    reply.rounds.push({ number: event.round, content: "", tools: [] });
    reply.waiting = true;
    return;
  }
  const round = reply.rounds[event.round - 1]!;
  reply.waiting = false;
  switch (event.type) {
    case "roundCompleted":
      round.metrics = { usage: event.usage, context: event.context };
      break;
    case "textDelta":
      round.content += event.content;
      break;
    case "toolCallGenerating":
    case "toolCallReady":
    case "toolCallStarted":
    case "toolCallFinished": {
      const status = event.type === "toolCallFinished"
        ? (event.success ? "succeeded" : "failed")
        : toolStages[event.type];
      // Some providers only report calls in the completed response.
      let tool = round.tools.find((item) => item.callId === event.callId);
      if (!tool) {
        tool = { callId: event.callId, name: event.name, status };
        round.tools.push(tool);
      }
      tool.name = event.name;
      tool.status = status;
      if ("arguments" in event) {
        // Always replace the preview, even when the final arguments cannot be shown.
        tool.parameters = event.arguments
          ? { values: event.arguments, preview: event.type === "toolCallReady" }
          : undefined;
      }
      break;
    }
  }
}

async function sendMessage() {
  const chat = current.value;
  const text = chat.draft.trim();
  if (!text || chat.response || chat.deleting || blocked.value || !currentUser.value) return;
  const response = new AbortController();
  chat.response = response;
  chat.error = "";
  confirmDelete.value = null;
  if (!chat.title) chat.title = Array.from(text.replace(/\s+/g, " ")).slice(0, 36).join("");
  conversations.value = [chat, ...conversations.value.filter((item) => item !== chat)];
  chat.messages.push({ role: "user", content: text });
  const reply = reactive<Reply>({ role: "assistant", rounds: [], waiting: true, cancelled: false });
  chat.messages.push(reply);
  chat.draft = "";
  void scrollMessages();

  try {
    if (!chat.sessionId) {
      const id = await createSession(connectionId);
      if (chat.response !== response) return;
      chat.sessionId = id;
    }
    const answer = await runAgent(
      chat.model,
      text,
      (event) => {
        if (chat.response !== response) return;
        updateReply(reply, event);
        if (event.type === "textDelta" || "callId" in event) chat.streaming = true;
        if (current.value === chat) void scrollMessages();
      },
      response.signal,
      chat.sessionId,
    );
    if (chat.response !== response) return;
    if (answer === null) reply.cancelled = true;
    else reply.rounds[reply.rounds.length - 1]!.content = answer;
  } catch (error) {
    if (chat.response === response) {
      chat.error = typeof error === "string"
        ? error
        : error instanceof Error ? error.message : "模型调用失败，请在 Tauri 桌面应用中重试。";
    }
  } finally {
    if (chat.response === response) {
      reply.waiting = false;
      closePendingTools(reply);
      if (!reply.cancelled && !reply.rounds.some((round) => round.content.trim() || round.tools.length)) {
        chat.messages.pop();
      }
      chat.response = null;
      chat.streaming = false;
      chat.stopping = false;
      if (current.value === chat) {
        await scrollMessages();
        if (current.value === chat && !chat.response) messageInput.value?.textareaRef?.focus();
      }
    }
  }
}

function stopResponse(event: MouseEvent) {
  const response = current.value.response;
  if (!response) return;
  event.preventDefault();
  if (response.signal.aborted) return;
  current.value.stopping = true;
  response.abort();
}

async function scrollMessages() {
  await nextTick();
  if (messageList.value) {
    messageList.value.scrollTop = messageList.value.scrollHeight;
  }
}

</script>

<template>
  <div class="h-dvh bg-default text-default">
    <div class="grid h-full grid-cols-[8rem_minmax(0,1fr)] sm:grid-cols-[14rem_minmax(0,1fr)]">
      <aside class="flex min-h-0 min-w-0 flex-col border-e border-default bg-muted/40 px-2 pt-5 pb-3 sm:px-3" aria-label="主侧边栏">
        <UButton color="neutral" variant="outline" icon="i-lucide-square-pen" class="mb-5 justify-center rounded-lg" @click="startConversation">
          新建对话
        </UButton>
        <section class="flex min-h-0 flex-1 flex-col" aria-labelledby="history-title">
          <h2 id="history-title" class="mb-2 px-2 text-xs font-medium text-muted">历史对话</h2>
          <p v-if="connecting" role="status" class="px-2 text-xs text-muted">正在加载…</p>
          <div v-if="historyError" class="px-2 text-xs text-error">
            <p role="alert">{{ historyError }}</p>
            <UButton size="xs" variant="ghost" @click="connected ? renewHistory() : loadHistory()">重试</UButton>
          </div>
          <ul class="min-h-0 space-y-1 overflow-y-auto pb-3">
            <li v-for="chat in conversations" :key="chat.key" class="rounded-lg"
              :class="current === chat ? 'bg-elevated' : 'hover:bg-muted'">
              <div class="flex min-w-0 items-center">
                <button type="button" class="flex min-w-0 flex-1 items-center gap-1.5 rounded-lg px-2 py-2.5 text-left text-sm"
                  :aria-current="current === chat ? 'true' : undefined" :aria-busy="!!chat.response" :title="chat.title || '新对话'"
                  @click="selectConversation(chat)">
                  <UIcon v-if="chat.response" name="i-lucide-loader-circle" class="size-3.5 shrink-0 text-primary motion-safe:animate-spin" aria-hidden="true" />
                  <span class="truncate">{{ chat.title || "新对话" }}</span>
                </button>
                <UButton v-if="!chat.response && chat.history !== 'loading' && confirmDelete !== chat.key" icon="i-lucide-trash-2"
                  :aria-label="'删除对话 ' + (chat.title || '新对话')" color="neutral" variant="ghost" size="xs"
                  class="me-1 shrink-0 text-muted hover:text-error" @click="confirmDelete = chat.key" />
              </div>
              <div v-if="confirmDelete === chat.key" class="flex flex-wrap justify-end gap-1 px-1 pb-1">
                <UButton size="xs" color="neutral" variant="ghost" :disabled="chat.deleting" @click="confirmDelete = null">取消</UButton>
                <UButton size="xs" color="error" variant="soft" :loading="chat.deleting" @click="removeConversation(chat)">确认删除</UButton>
              </div>
            </li>
          </ul>
        </section>
        <footer class="shrink-0 border-t border-default pt-3">
          <UDropdownMenu
            v-model:open="userMenuOpen"
            :modal="false"
            :items="userMenuItems"
            :content="{ side: 'top', align: 'start', sideOffset: 8 }"
            :ui="{ content: 'w-48' }"
          >
            <UButton
              aria-label="用户菜单"
              color="neutral"
              variant="ghost"
              trailing-icon="i-lucide-chevrons-up-down"
              class="w-full justify-start rounded-xl p-2 data-[state=open]:bg-elevated"
              :ui="{ trailingIcon: 'ms-auto' }"
            >
              <UAvatar icon="i-lucide-user" size="sm" />
              <span class="min-w-0 truncate" :title="user.email">{{ user.display_name || user.email }}</span>
            </UButton>
          </UDropdownMenu>
        </footer>
      </aside>
      <main class="mx-auto flex h-full min-h-0 w-full min-w-0 max-w-5xl flex-col px-3 py-4 sm:p-6">
        <header class="border-b border-default pb-4">
          <h1 class="text-xl font-semibold">AI Agent</h1>
        </header>
        <section
          id="messages"
          ref="messageList"
          class="flex min-h-0 flex-1 flex-col gap-6 overflow-y-auto px-1 py-6"
          role="log"
          aria-label="对话消息"
        >
          <p v-if="current.history === 'loading'" role="status" class="text-sm text-muted">正在读取对话…</p>
          <UButton v-if="current.history === 'failed'" class="self-start" variant="soft" @click="selectConversation(current)">重新读取</UButton>
          <article
            v-for="(message, index) in messages"
            :key="index"
            :data-role="message.role"
            :aria-busy="isSending && message.role === 'assistant' && index === messages.length - 1"
            class="max-w-[85%]"
            :class="message.role === 'user' ? 'self-end' : 'self-start'"
          >
            <div class="mb-1.5 text-xs text-muted" :class="{ 'text-end': message.role === 'user' }">
              {{ message.role === "user" ? "你" : "AI" }}
            </div>
            <p v-if="message.role === 'user'" class="rounded-2xl bg-elevated px-4 py-2.5 text-sm leading-7 whitespace-pre-wrap wrap-anywhere">{{ message.content }}</p>
            <template v-else>
              <div v-for="round in message.rounds" :key="round.number" :data-round="round.number">
                <p v-if="round.content" class="text-sm leading-7 whitespace-pre-wrap wrap-anywhere">{{ round.content }}</p>
                <div
                  v-for="tool in round.tools"
                  :key="tool.callId"
                  class="my-2 w-fit max-w-full overflow-hidden rounded-lg border border-default text-xs text-muted"
                  :data-tool="tool.name"
                >
                  <div class="flex flex-wrap items-center gap-2 px-2.5 py-1.5">
                    <span v-if="tool.status === 'generating' || tool.status === 'running'" aria-hidden="true" class="i-lucide-loader-circle size-4 shrink-0 motion-safe:animate-spin" />
                    <span v-else-if="tool.status === 'ready'" aria-hidden="true" class="i-lucide-clock size-4 shrink-0" />
                    <span v-else aria-hidden="true" class="size-4 shrink-0" :class="tool.name === 'calculator' ? 'i-lucide-calculator' : 'i-lucide-wrench'" />
                    <span class="min-w-0 wrap-anywhere">{{ tool.name }}</span>
                    <span class="ms-auto" :class="{ 'text-error': tool.status === 'failed', 'text-success': tool.status === 'succeeded' }">{{ toolLabels[tool.status] }}</span>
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
              <p v-if="message.waiting" class="text-sm leading-7 text-muted">正在思考…</p>
              <p v-if="message.cancelled" class="mt-1 text-xs text-muted">已停止输出</p>
              <TokenSummary :rounds="message.rounds" />
            </template>
          </article>
        </section>
        <UChatPrompt
          id="message-input"
          ref="messageInput"
          v-model="current.draft"
          :autofocus="true"
          :autoresize="false"
          :rows="2"
          :status="isSending ? (current.streaming ? 'streaming' : 'submitted') : 'ready'"
          aria-label="消息"
          placeholder="输入消息…"
          color="neutral"
          class="shrink-0 rounded-2xl p-3"
          :ui="{ footer: 'justify-between gap-2', base: 'resize-none text-sm leading-6' }"
          @submit="sendMessage"
        >
          <template #footer>
            <USelect
              v-model="current.model"
              :items="models"
              :disabled="isSending"
              :content="{ side: 'top', align: 'start', sideOffset: 8 }"
              aria-label="选择模型"
              color="neutral"
              variant="soft"
              size="sm"
              class="min-w-0 max-w-[65%]"
            />
            <UButton
              id="send-button"
              :type="isSending ? 'button' : 'submit'"
              color="neutral"
              :icon="isSending ? 'i-lucide-square' : 'i-lucide-arrow-up'"
              class="shrink-0"
              :loading="current.stopping"
              :disabled="current.stopping || current.deleting || (!isSending && (blocked || !current.draft.trim()))"
              @click="stopResponse"
            >
              {{ current.stopping ? "正在停止…" : isSending ? "停止" : "发送" }}
            </UButton>
          </template>
        </UChatPrompt>
        <p v-if="current.error" class="mt-2 text-xs leading-5 text-error" role="alert">{{ current.error }}</p>
      </main>
    </div>
  </div>
</template>
