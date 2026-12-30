import { ref, shallowRef } from "vue";
import { AuthClient, type AuthUser } from "../api/http/auth";

export const currentUser = shallowRef<AuthUser | null>(null);
export const loginLoading = ref(false);
export const loginError = ref("");
export const auth = new AuthClient(import.meta.env.VITE_API_URL || "http://127.0.0.1:3000", user => {
  currentUser.value = user;
});
if (import.meta.hot) import.meta.hot.dispose(() => auth.dispose());

export async function signIn(email: string, password: string) {
  if (loginLoading.value) return;
  loginLoading.value = true;
  loginError.value = "";
  try { await auth.login(email, password); }
  catch (error) { loginError.value = error instanceof Error ? error.message : "登录失败，请稍后重试。"; }
  finally { loginLoading.value = false; }
}

export async function signOut() {
  loginError.value = "";
  try { await auth.logout(); }
  catch { loginError.value = "已清除本机登录状态，但未能结束远端会话，请检查网络。"; }
}
