<script setup lang="ts">
import Slider from "./components/Slider.vue";
import Tooltip from "./components/Tooltip.vue";
import AppEditor from "./components/AppEditor.vue";
import { ref, onMounted, onUnmounted } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { useFetchStore } from "./stores/fetch";
import { AppEntry } from "./types/app";

const fetchStore = useFetchStore();

const tooltipText = ref("");
const tooltipVisible = ref(false);
const editorVisible = ref(false);

let unlisteners: UnlistenFn[] = [];

onMounted(async () => {
  unlisteners = await Promise.all([
    listen("show-editor", () => {
      editorVisible.value = true;
    }),
    // tray "Refresh Apps" runs in the backend and pushes the result here
    listen<AppEntry[]>("apps-updated", (event) => {
      fetchStore.appList = event.payload;
    }),
    listen<string>("apps-refresh-failed", (event) => {
      showError(`Refresh failed: ${event.payload}`);
    }),
  ]);
});

onUnmounted(() => unlisteners.forEach((unlisten) => unlisten()));

function showTooltip(text: string) {
  tooltipText.value = text;
  tooltipVisible.value = true;
}

function hideTooltip() {
  tooltipVisible.value = false;
}

let errorTimer: ReturnType<typeof setTimeout> | undefined;

function showError(text: string) {
  clearTimeout(errorTimer);
  showTooltip(text);
  errorTimer = setTimeout(hideTooltip, 3000);
}
</script>

<template>
  <main class="container hide-scrollbar">
    <div class="flexbox">
      <Tooltip :text="tooltipText" :visible="tooltipVisible" />
    </div>

    <!-- visibility, not v-if/v-show: the slider keeps its layout for when the editor closes -->
    <Slider
      :style="{ visibility: editorVisible ? 'hidden' : 'visible' }"
      @hover="showTooltip"
      @leave="hideTooltip"
      @error="showError"
    />

    <AppEditor :visible="editorVisible" @close="editorVisible = false" />
  </main>
</template>

<style>
:root {
  /* the one font setting for the whole app; the font is bundled in main.ts */
  font-family: "Open Sans Variable", "Open Sans", Avenir, Helvetica, Arial, sans-serif;

  font-size: 16px;

  color: #0f0f0f;

  background-color: transparent;

  font-synthesis: none;
  text-rendering: optimizeLegibility;
  -webkit-font-smoothing: antialiased;
  -moz-osx-font-smoothing: grayscale;
  -webkit-text-size-adjust: 100%;
}

.container {
  margin-top: 0.25rem;
  padding-top: 10vh;
  display: flex;
  flex-direction: column;
  justify-content: flex-end;
  text-align: center;
  position: relative;
}

.flexbox {
  display: flex;
  flex-direction: column;
  justify-content: center;
  align-items: center;
}

body {
  margin: 0;
  overflow: hidden; /* Hide scrollbars */
}
</style>
