<script setup lang="ts">
import { RouterView } from "vue-router";
import { auth, currentUser } from "../state/auth";
import { provideWorkspace } from "../state/workspace";

provideWorkspace(currentUser.value!, auth);
</script>

<template>
  <RouterView v-slot="{ Component }">
    <KeepAlive include="Home">
      <component :is="Component" />
    </KeepAlive>
  </RouterView>
</template>
