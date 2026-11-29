<script setup lang="ts">
import { ref } from "vue";
import UButton from "@nuxt/ui/components/Button.vue";
import UFormField from "@nuxt/ui/components/FormField.vue";
import UInput from "@nuxt/ui/components/Input.vue";

defineProps<{ loading: boolean; error: string }>();
const emit = defineEmits<{ login: [email: string, password: string]; clearError: [] }>();
const email = ref("");
const password = ref("");
const showPassword = ref(false);

function submit() {
  if (!email.value.trim() || !password.value) return;
  emit("login", email.value.trim(), password.value);
  password.value = "";
}
</script>

<template>
  <main class="flex min-h-dvh items-center justify-center bg-muted/30 px-5 py-10">
    <section class="w-full max-w-sm" aria-labelledby="login-title">
      <div class="mb-8 flex items-center gap-3">
        <span class="flex size-11 items-center justify-center rounded-2xl bg-inverted text-inverted" aria-hidden="true">
          <svg viewBox="0 0 24 24" class="size-6" fill="none" stroke="currentColor" stroke-width="1.5"><rect x="4" y="7" width="16" height="13" rx="4" /><path d="M12 3v4M8 12h.01M16 12h.01M9 16h6" stroke-linecap="round" /></svg>
        </span>
        <span class="text-lg font-semibold tracking-tight">AI Agent</span>
      </div>
      <div class="rounded-3xl border border-default bg-default p-7 shadow-sm sm:p-8">
        <h1 id="login-title" class="text-2xl font-semibold tracking-tight">欢迎回来</h1>
        <p class="mt-2 text-sm leading-6 text-muted">登录你的账号，开始与 AI 协作。</p>
        <form class="mt-7 flex flex-col gap-5" @submit.prevent="submit" @input="emit('clearError')">
          <UFormField label="邮箱" name="email" required>
            <UInput id="login-email" v-model="email" type="email" placeholder="输入邮箱地址" autocomplete="username" inputmode="email" :maxlength="254" :disabled="loading" required class="w-full" size="lg" />
          </UFormField>
          <UFormField label="密码" name="password" required>
            <div class="relative">
              <UInput id="login-password" v-model="password" :type="showPassword ? 'text' : 'password'" placeholder="输入密码" autocomplete="current-password" :maxlength="1024" :disabled="loading" required class="w-full" size="lg" :ui="{ base: 'pe-16' }" />
              <button type="button" class="absolute inset-y-0 end-0 px-3 text-xs text-muted hover:text-default focus-visible:outline-2 focus-visible:outline-offset-2" :aria-label="showPassword ? '隐藏密码' : '显示密码'" :aria-pressed="showPassword" @click="showPassword = !showPassword">{{ showPassword ? '隐藏' : '显示' }}</button>
            </div>
          </UFormField>
          <p v-if="error" id="login-error" class="rounded-lg bg-error/10 px-3 py-2 text-sm leading-6 text-error" role="alert">{{ error }}</p>
          <UButton id="login-submit" type="submit" block size="lg" color="neutral" :loading="loading" :disabled="loading || !email.trim() || !password" :aria-describedby="error ? 'login-error' : undefined" class="mt-1 justify-center">{{ loading ? '正在登录…' : '登录' }}</UButton>
        </form>
      </div>
      <p class="mt-6 text-center text-xs leading-5 text-muted">账号由管理员开通。如需帮助，请联系管理员。</p>
    </section>
  </main>
</template>
