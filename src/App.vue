<script setup lang="ts">
import { onBeforeUnmount, ref } from "vue";
import UApp from "@nuxt/ui/components/App.vue";
import { zh_cn } from "@nuxt/ui/locale";
import HomePage from "./pages/Home.vue";
import LoginPage from "./pages/Login.vue";
import { AuthClient, type AuthUser } from "./api/auth";
import { setModelSettingsUser } from "./utils/model-settings";

const currentUser = ref<AuthUser | null>(null);
const loginLoading = ref(false);
const loginError = ref("");
const auth = new AuthClient(import.meta.env.VITE_API_URL || "http://127.0.0.1:3000", (user) => {
  setModelSettingsUser(user?.id ?? null);
  currentUser.value = user;
});
onBeforeUnmount(() => auth.dispose());

async function signIn(email: string, password: string) {
  if (loginLoading.value) return;
  loginLoading.value = true;
  loginError.value = "";
  try { await auth.login(email, password); }
  catch (error) { loginError.value = error instanceof Error ? error.message : "登录失败，请稍后重试。"; }
  finally { loginLoading.value = false; }
}

async function signOut() {
  loginError.value = "";
  try { await auth.logout(); }
  catch { loginError.value = "已清除本机登录状态，但未能结束远端会话，请检查网络。"; }
}
</script>

<template>
  <UApp :locale="zh_cn" :toaster="null">
    <LoginPage v-if="!currentUser" :loading="loginLoading" :error="loginError" @login="signIn" @clear-error="loginError = ''" />
    <HomePage v-else :key="currentUser.id" :user="currentUser" :auth="auth" @logout="signOut" />
  </UApp>
</template>
