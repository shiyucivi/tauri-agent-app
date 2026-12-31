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
import { AgentRunFailure, failureMessage, runAgent, type SavedRun } from "../api/tauri/agent";
import {
  connectHistory, createSession, deleteSession, disconnectHistory, openSession, refreshHistory, selectAnswer, type AnswerVersion, type SavedExchange,
} from "../api/tauri/history";
import { closePendingTools, updateReply, type Round } from "../state/reply";
import { formatDuration, formatUsage } from "../state/runMetrics";
import ReplyRounds from "../components/ReplyRounds.vue";
import RunHistory from "../components/RunHistory.vue";
import ReplyActions from "../components/ReplyActions.vue";
import TokenSummary from "../components/TokenSummary.vue";
import { auth, currentUser, signOut } from "../state/auth";

defineOptions({ name: "Home" });
const user = currentUser.value!;

const models = ["qwen3.8-flash", "qwen3.8-max"];
type Reply = {
  role: "assistant";
  rounds: Round[];
  waiting: boolean;
  cancelled: boolean;
  failure?: string;
  runId?: string;
  exchangeId?: string;
  durationMs?: number | null;
  metrics?: SavedExchange["metrics"];
  versions: AnswerVersion[];
};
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
  selecting: boolean;
  history: "unopened" | "loading" | "ready" | "failed";
};
let nextKey = 0;
function newConversation(model: string): Conversation {
  return reactive<Conversation>({
    key: ++nextKey, title: "", messages: [], draft: "", model, error: "",
    response: null, streaming: false, stopping: false, deleting: false, selecting: false, history: "ready",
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
const blocked = computed(() => current.value.selecting || connecting.value || !!historyError.value || current.value.history !== "ready");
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
      for (const run of saved) {
        restored.push({ role: "user", content: run.user }, restoreReply(run));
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
  if (chat.response || chat.selecting || chat.deleting || chat.history === "loading") return;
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

function restoreReply(run: SavedExchange): Reply {
  return {
    role: "assistant", waiting: false, cancelled: run.status === "cancelled",
    runId: run.runId, exchangeId: run.exchangeId, versions: run.versions,
    metrics: run.metrics, durationMs: run.metrics.durationMs,
    rounds: run.status === "succeeded" ? [{ number: run.metrics.rounds || 1, content: run.assistant, tools: [] }] : [],
    failure: run.status === "failed" ? failureMessage(run.errorCode) : undefined,
  };
}

async function switchVersion(displayed: Reply, runId: string) {
  const chat = current.value;
  if (blocked.value || chat.response || chat.deleting || !chat.sessionId || !displayed.runId
      || chat.messages[chat.messages.length - 1] !== displayed || !displayed.versions.some((v) => v.runId === runId)) return;
  chat.selecting = true;
  chat.error = "";
  try {
    const chosen = await selectAnswer(connectionId, chat.sessionId, displayed.runId, runId);
    if (disposed) return;
    chat.messages[chat.messages.length - 1] = restoreReply(chosen);
    if (models.includes(chosen.model)) chat.model = chosen.model;
    conversations.value = [chat, ...conversations.value.filter((item) => item !== chat)];
    if (current.value === chat) void scrollMessages();
  } catch (error) {
    chat.error = typeof error === "string" ? error : "无法切换回答版本，请重新加载对话。";
  } finally {
    chat.selecting = false;
  }
}

async function sendMessage(previous?: Reply, model = current.value.model) {
  const chat = current.value;
  const question = chat.messages[chat.messages.length - 2];
  if (previous && (!previous.runId || chat.messages[chat.messages.length - 1] !== previous || question?.role !== "user")) return;
  const text = previous && question?.role === "user" ? question.content : chat.draft.trim();
  if (!text || chat.response || chat.deleting || blocked.value || !currentUser.value) return;
  chat.model = model;
  const response = new AbortController();
  chat.response = response;
  chat.error = "";
  confirmDelete.value = null;
  if (!chat.title) chat.title = Array.from(text.replace(/\s+/g, " ")).slice(0, 36).join("");
  conversations.value = [chat, ...conversations.value.filter((item) => item !== chat)];
  const reply = reactive<Reply>({ role: "assistant", rounds: [], waiting: true, cancelled: false, versions: [] });
  if (previous) {
    chat.messages[chat.messages.length - 1] = reply;
  } else {
    chat.messages.push({ role: "user", content: text }, reply);
    chat.draft = "";
  }
  const onSaved = (saved: SavedRun) => {
    if (chat.response === response) Object.assign(reply, saved);
  };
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
      previous?.runId,
      onSaved,
    );
    if (chat.response !== response) return;

    if (answer === null) {
      reply.cancelled = true;
    } else {
      if (!reply.rounds.length) reply.rounds.push({ number: 1, content: "", tools: [] });
      reply.rounds[reply.rounds.length - 1]!.content = answer;
      if (reply.runId) reply.versions = [...(previous?.versions ?? []), { runId: reply.runId, model }];
    }
  } catch (error) {
    if (chat.response === response) {
      if (error instanceof AgentRunFailure) {
        reply.failure = error.message;
      } else chat.error = typeof error === "string"
        ? error
        : error instanceof Error ? error.message : "模型调用失败，请在 Tauri 桌面应用中重试。";
    }
  } finally {
    if (chat.response === response) {
      reply.waiting = false;
      closePendingTools(reply);
      if (previous && (!reply.runId || (previous.versions.length && !reply.versions.length))) {
        // An unsuccessful regeneration must leave the selected answer in place.
        chat.messages[chat.messages.length - 1] = previous;
        if (!chat.error) chat.error = reply.failure ?? "已停止重新生成，保留原回答。";
      } else if (!reply.cancelled && !reply.failure && !reply.rounds.some((round) => round.content.trim() || round.tools.length)) {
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
              <ReplyRounds :rounds="message.rounds" />
              <p v-if="message.waiting" class="text-sm leading-7 text-muted">正在思考…</p>
              <p v-if="message.cancelled" class="mt-1 text-xs text-muted">已停止输出</p>
              <p v-if="message.failure" class="mt-1 text-xs text-error" role="alert">{{ message.failure }}</p>
              <p v-if="message.metrics" class="mt-2 text-xs leading-5 text-muted tabular-nums">{{ formatUsage(message.metrics) }}</p>
              <TokenSummary v-else :rounds="message.rounds" :finished="!!message.runId" />
              <RunHistory v-if="message.runId && message.exchangeId" :key="message.runId"
                :connection-id="connectionId" :exchange-id="message.exchangeId" :displayed-run-id="message.runId"
                :duration="formatDuration(message.durationMs ?? null)" />
              <ReplyActions
                v-if="index === messages.length - 1 && message.runId && !isSending"
                :versions="message.versions" :run-id="message.runId" :model="current.model" :models="models"
                :disabled="blocked || current.deleting" :selecting="current.selecting"
                @retry="sendMessage(message, $event)" @select="switchVersion(message, $event)"
              />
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
          @submit="sendMessage()"
        >
          <template #footer>
            <USelect
              v-model="current.model"
              :items="models"
              :disabled="isSending || current.selecting"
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
