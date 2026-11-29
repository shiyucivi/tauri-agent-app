<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref } from "vue";
import UApp from "@nuxt/ui/components/App.vue";
import UAvatar from "@nuxt/ui/components/Avatar.vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UChatPrompt from "@nuxt/ui/components/ChatPrompt.vue";
import UDropdownMenu from "@nuxt/ui/components/DropdownMenu.vue";
import type { DropdownMenuItem } from "@nuxt/ui";
import { zh_cn } from "@nuxt/ui/locale";
import ModelSelector from "./components/ModelSelector.vue";
import SettingsPage from "./components/SettingsPage.vue";
import LoginPage from "./components/LoginPage.vue";
import { AuthClient, type AuthUser } from "./auth";
import { streamChat } from "./chat-stream";
import { loadModelSettings, saveModelSettings, setModelSettingsUser, type ModelSettings } from "./model-settings";

const messages = ref<{ role: "user" | "assistant"; content: string }[]>([]);
const draft = ref("");
const messageList = ref<HTMLElement | null>(null);
const messageInput = ref<{ textareaRef: HTMLTextAreaElement | null } | null>(null);
const currentPage = ref<"chat" | "settings">("chat");
const userMenuOpen = ref(false);
const settings = ref<ModelSettings>({ models: [], selectedModelId: "" });
const storageError = ref("");
const chatError = ref("");
const isSending = ref(false);
const isStreaming = ref(false);
const currentUser = ref<AuthUser | null>(null);
const loginLoading = ref(false);
const loginError = ref("");
let conversationGeneration = 0;
const auth = new AuthClient(import.meta.env.VITE_API_URL || "http://127.0.0.1:3000", (user) => {
  if (currentUser.value?.id === user?.id) { currentUser.value = user; return; }
  currentUser.value = user;
  ++conversationGeneration;
  isSending.value = false;
  isStreaming.value = false;
  setModelSettingsUser(user?.id ?? null);
  messages.value = [];
  draft.value = "";
  currentPage.value = "chat";
  settings.value = { models: [], selectedModelId: "" };
  chatError.value = "";
  storageError.value = "";
  if (user) {
    try { settings.value = loadModelSettings(); }
    catch { storageError.value = "无法读取本地模型配置，请在用户设置中重新配置。"; }
  }
});
onBeforeUnmount(() => auth.dispose());
const userMenuItems: DropdownMenuItem[] = [
  { label: "用户设置", type: "label" },
  { label: "设置", icon: "i-lucide-settings", onSelect: openSettings },
  { label: "退出登录", icon: "i-lucide-log-out", onSelect: () => { void signOut(); } },
];

async function signIn(email: string, password: string) {
  if (loginLoading.value) return;
  loginLoading.value = true;
  loginError.value = "";
  try { await auth.login(email, password); }
  catch (error) { loginError.value = error instanceof Error ? error.message : "登录失败，请稍后重试。"; }
  finally { loginLoading.value = false; }
}

async function signOut() {
  userMenuOpen.value = false;
  loginError.value = "";
  try { await auth.logout(); }
  catch { loginError.value = "已清除本机登录状态，但未能结束远端会话，请检查网络。"; }
}

function applySettings(value: ModelSettings) {
  settings.value = value;
  storageError.value = "";
}

function selectModel(id: string) {
  try {
    applySettings(saveModelSettings({ ...settings.value, selectedModelId: id }));
  } catch {
    storageError.value = "无法保存模型选择，请检查本地存储空间或权限。";
  }
}

function openSettings() {
  userMenuOpen.value = false;
  currentPage.value = "settings";
}

async function showChat() {
  currentPage.value = "chat";
  await scrollMessages();
  messageInput.value?.textareaRef?.focus();
}

async function sendMessage() {
  const text = draft.value.trim();
  if (!text || isSending.value) return;
  const generation = conversationGeneration;
  const model = settings.value.models.find((item) => item.id === settings.value.selectedModelId);
  if (!model) {
    chatError.value = "请先在用户设置中配置并选择模型。";
    return;
  }
  isSending.value = true;
  isStreaming.value = false;
  chatError.value = "";
  messages.value.push({ role: "user", content: text });
  const replyIndex = messages.value.push({ role: "assistant", content: "" }) - 1;
  const reply = messages.value[replyIndex]!;
  draft.value = "";
  await scrollMessages();

  try {
    await auth.getUser();
    if (generation !== conversationGeneration) return;
    await streamChat(
      { baseUrl: model.baseUrl, apiKey: model.apiKey, model: model.model },
      text,
      (content) => {
        if (generation !== conversationGeneration) return;
        reply.content += content;
        isStreaming.value = true;
        void scrollMessages();
      },
    );
  } catch (error) {
    if (generation !== conversationGeneration) return;
    if (!reply.content.trim()) messages.value.splice(replyIndex, 1);
    chatError.value = typeof error === "string"
      ? error
      : error instanceof Error ? error.message : "模型调用失败，请在 Tauri 桌面应用中检查配置后重试。";
  } finally {
    if (generation !== conversationGeneration) return;
    isSending.value = false;
    isStreaming.value = false;
    await scrollMessages();
    messageInput.value?.textareaRef?.focus();
  }
}

async function scrollMessages() {
  await nextTick();
  if (messageList.value) {
    messageList.value.scrollTop = messageList.value.scrollHeight;
  }
}

</script>

<template>
  <UApp :locale="zh_cn" :toaster="null">
    <LoginPage v-if="!currentUser" :loading="loginLoading" :error="loginError" @login="signIn" @clear-error="loginError = ''" />
    <div v-else class="h-dvh bg-default text-default">
      <div v-show="currentPage === 'chat'" class="grid h-full grid-cols-[8rem_minmax(0,1fr)] sm:grid-cols-[14rem_minmax(0,1fr)]">
        <aside class="flex min-w-0 flex-col border-e border-default bg-muted/40 px-2 pt-6 pb-3 sm:px-3" aria-label="主侧边栏">
          <section class="min-h-0 flex-1" aria-labelledby="history-title">
            <h2 id="history-title" class="px-3 text-xs font-medium text-muted">历史对话</h2>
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
                aria-label="用户设置"
                color="neutral"
                variant="ghost"
                trailing-icon="i-lucide-chevrons-up-down"
                class="w-full justify-start rounded-xl p-2 data-[state=open]:bg-elevated"
                :ui="{ trailingIcon: 'ms-auto' }"
              >
                <UAvatar icon="i-lucide-user" size="sm" />
                <span class="min-w-0 truncate" :title="currentUser.email">{{ currentUser.display_name || currentUser.email }}</span>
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
              <p
                class="text-sm leading-7 whitespace-pre-wrap wrap-anywhere"
                :class="{ 'rounded-2xl bg-elevated px-4 py-2.5': message.role === 'user' }"
              >{{ message.content || (isSending && message.role === 'assistant' ? '正在思考…' : '') }}</p>
            </article>
          </section>
          <UChatPrompt
            id="message-input"
            ref="messageInput"
            v-model="draft"
            :autofocus="false"
            :autoresize="false"
            :rows="2"
            :status="isSending ? (isStreaming ? 'streaming' : 'submitted') : 'ready'"
            aria-label="消息"
            placeholder="输入消息…"
            color="neutral"
            class="shrink-0 rounded-2xl p-3"
            :ui="{ footer: 'justify-between', base: 'resize-none text-sm leading-6' }"
            @submit="sendMessage"
          >
            <template #footer>
              <ModelSelector
                :models="settings.models"
                :selected-model-id="settings.selectedModelId"
                @select="selectModel"
              />
              <UButton
                id="send-button"
                type="submit"
                color="neutral"
                icon="i-lucide-arrow-up"
                :loading="isSending"
                :disabled="isSending || !draft.trim()"
              >
                {{ isSending ? "发送中…" : "发送" }}
              </UButton>
            </template>
          </UChatPrompt>
          <p v-if="chatError" class="mt-2 text-xs leading-5 text-error" role="alert">{{ chatError }}</p>
          <p v-if="storageError" class="mt-2 text-xs leading-5 text-error" role="alert">{{ storageError }}</p>
        </main>
      </div>
      <SettingsPage
        v-if="currentPage === 'settings'"
        :settings="settings"
        @update:settings="applySettings"
        @back="showChat"
      />
    </div>
  </UApp>
</template>
