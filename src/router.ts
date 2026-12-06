import { createRouter, createWebHashHistory } from "vue-router";
import { currentUser } from "./state/auth";

export const router = createRouter({
  history: createWebHashHistory(),
  routes: [
    { path: "/login", name: "login", component: () => import("./pages/Login.vue") },
    {
      path: "/",
      name: "chat",
      component: () => import("./pages/Home.vue"),
      meta: { requiresAuth: true },
    },
    { path: "/:pathMatch(.*)*", redirect: "/" },
  ],
});

router.beforeEach(to => {
  if (to.meta.requiresAuth && !currentUser.value) {
    return { name: "login", replace: true };
  }
  if (to.name === "login" && currentUser.value) return { name: "chat" };
});
