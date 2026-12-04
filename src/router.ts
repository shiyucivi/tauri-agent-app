import { createRouter, createWebHashHistory } from "vue-router";
import { currentUser } from "./state/auth";

export function loginDestination(redirect: unknown) {
  return redirect === "/settings" ? "/settings" : "/";
}

export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/login", name: "login", component: () => import("./pages/Login.vue") },
    {
      path: "/",
      component: () => import("./pages/Workspace.vue"),
      meta: { requiresAuth: true },
      children: [
        { path: "", name: "chat", component: () => import("./pages/Home.vue") },
        { path: "settings", name: "settings", component: () => import("./pages/Settings.vue") },
      ],
    },
    { path: "/:pathMatch(.*)*", redirect: "/" },
  ],
});

router.beforeEach(to => {
  if (to.meta.requiresAuth && !currentUser.value) {
    return { name: "login", query: { redirect: to.path }, replace: true };
  }
  if (to.name === "login" && currentUser.value) return loginDestination(to.query.redirect);
});
