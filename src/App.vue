<script setup lang="ts">
import { watch } from "vue";
import { RouterView } from "vue-router";
import UApp from "@nuxt/ui/components/App.vue";
import { zh_cn } from "@nuxt/ui/locale";
import { currentUser } from "./state/auth";
import { loginDestination, router } from "./router";

watch(() => currentUser.value?.id, id => {
  if (!id) void router.replace({ name: "login" });
  else if (router.currentRoute.value.name === "login") {
    void router.replace(loginDestination(router.currentRoute.value.query.redirect));
  }
});
</script>

<template>
  <UApp :locale="zh_cn" :toaster="null">
    <RouterView />
  </UApp>
</template>
