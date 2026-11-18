<script setup lang="ts">
import { ref, computed, watch, nextTick, onUnmounted } from "vue";
import { invoke } from "@tauri-apps/api/core";
import { useFetchStore } from "../stores/fetch";
import type { AppEntry } from "../types/app";
import { useCardReorder } from "../composables/useCardReorder";
import AppEditCard from "./AppEditCard.vue";

const props = defineProps<{
  visible: boolean;
}>();

const emit = defineEmits<{ close: [] }>();

const fetchStore = useFetchStore();
const localApps = ref<AppEntry[]>([]);
const isSaving = ref(false);
const errorMsg = ref("");
const confirmingDiscard = ref(false);
// serialized list as it was when the editor opened, to detect unsaved edits
const snapshot = ref("");

const isDirty = computed(
  () => JSON.stringify(localApps.value) !== snapshot.value,
);

const {
  listRef,
  selectedIds,
  selectedCount,
  clearSelection,
  onCardClick,
  draggingId,
  isGroupDrag,
} = useCardReorder(localApps);

// Initialize local list from store when modal opens
watch(
  () => props.visible,
  (visible) => {
    if (visible) {
      localApps.value = fetchStore.appList.map((app) => ({ ...app }));
      snapshot.value = JSON.stringify(localApps.value);
      errorMsg.value = "";
      confirmingDiscard.value = false;
      clearSelection();
      window.addEventListener("keydown", onKeydown);
    } else {
      window.removeEventListener("keydown", onKeydown);
    }
  },
  { immediate: true },
);

onUnmounted(() => window.removeEventListener("keydown", onKeydown));

// Esc backs out of the discard prompt, then clears the selection, then asks to close; Ctrl+S saves
function onKeydown(e: KeyboardEvent) {
  if (e.key === "Escape") {
    e.preventDefault();
    if (confirmingDiscard.value) {
      confirmingDiscard.value = false;
    } else if (selectedCount.value > 0) {
      clearSelection();
    } else {
      requestClose();
    }
  } else if (e.ctrlKey && e.key.toLowerCase() === "s") {
    e.preventDefault();
    if (isDirty.value && !isSaving.value) {
      saveChanges();
    }
  }
}

function addApp() {
  localApps.value.push({
    id: crypto.randomUUID(),
    name: "New App",
    exe: "",
    publisher: "Custom",
    icon: null,
  });
  // Auto-scroll list to bottom after adding
  nextTick(() => {
    if (listRef.value) {
      listRef.value.scrollTop = listRef.value.scrollHeight;
    }
  });
}

function removeApp(index: number) {
  localApps.value.splice(index, 1);
}

function moveApp(index: number, direction: -1 | 1) {
  const target = index + direction;
  if (target < 0 || target >= localApps.value.length) return;
  const [app] = localApps.value.splice(index, 1);
  localApps.value.splice(target, 0, app);
}

async function saveChanges() {
  errorMsg.value = "";
  // Simple validation
  for (const [i, app] of localApps.value.entries()) {
    if (!app.name.trim()) {
      errorMsg.value = `App #${i + 1} must have a name.`;
      return;
    }
    if (!app.exe.trim()) {
      errorMsg.value = `App "${app.name}" must have an executable path.`;
      return;
    }
  }

  isSaving.value = true;
  try {
    await invoke("update_apps", { apps: localApps.value });
    // re-resolves icons, so new or changed exes get theirs
    await fetchStore.refreshApps();
    closeEditor();
  } catch (err) {
    errorMsg.value = String(err) || "Failed to save changes.";
  } finally {
    isSaving.value = false;
  }
}

// every way of dismissing the editor must also shrink/reposition the window
function closeEditor() {
  confirmingDiscard.value = false;
  emit("close");
  invoke("reset_window").catch(console.error);
}

// dismiss requests (overlay click, ×, Cancel) ask first when there are unsaved edits
function requestClose() {
  if (isDirty.value) {
    confirmingDiscard.value = true;
    return;
  }
  closeEditor();
}
</script>

<template>
  <Transition name="fade">
    <div v-if="visible" class="editor-overlay" @click.self="requestClose">
      <div class="editor-modal">
        <div class="editor-header">
          <h2>Manage Applications</h2>
          <span v-if="selectedCount > 0" class="selection-pill">
            {{ selectedCount }} selected · Esc to clear
          </span>
          <button
            class="btn-close"
            title="Close"
            aria-label="Close"
            @click="requestClose"
          >
            &times;
          </button>
        </div>

        <div v-if="confirmingDiscard" class="discard-banner">
          <span>You have unsaved changes. Discard them?</span>
          <div class="discard-actions">
            <button class="btn-ghost" @click="confirmingDiscard = false">
              Keep editing
            </button>
            <button class="btn-danger" @click="closeEditor">Discard</button>
          </div>
        </div>

        <div v-if="errorMsg" class="error-banner">
          {{ errorMsg }}
        </div>

        <div ref="listRef" class="editor-list hide-scrollbar">
          <AppEditCard
            v-for="(app, index) in localApps"
            :key="app.id"
            :app="app"
            :can-move-up="index > 0"
            :can-move-down="index < localApps.length - 1"
            :selected="selectedIds.has(app.id)"
            :companion="
              isGroupDrag && selectedIds.has(app.id) && app.id !== draggingId
            "
            :group-count="isGroupDrag && app.id === draggingId ? selectedCount : 0"
            @click="onCardClick($event, app)"
            @move="moveApp(index, $event)"
            @remove="removeApp(index)"
          />

          <div v-if="localApps.length === 0" class="empty-state">
            No applications configured. Click below to add one.
          </div>
        </div>

        <div class="editor-footer">
          <button class="btn-secondary" @click="addApp">
            + Add Application
          </button>
          <div class="footer-right">
            <button class="btn-ghost" @click="requestClose">Cancel</button>
            <button
              class="btn-primary"
              :disabled="isSaving || !isDirty"
              @click="saveChanges"
            >
              {{ isSaving ? "Saving..." : "Save Changes" }}
            </button>
          </div>
        </div>
      </div>
    </div>
  </Transition>
</template>

<style scoped>
/* open/close fade for the overlay */
.fade-enter-active,
.fade-leave-active {
  transition: opacity 0.5s cubic-bezier(0.55, 0, 0.1, 1);
}

.fade-enter-from,
.fade-leave-to {
  opacity: 0;
}

.editor-overlay {
  position: fixed;
  inset: 0;
  z-index: 100;
  display: flex;
  justify-content: center;
  align-items: center;
  backdrop-filter: blur(8px);
}

.editor-modal {
  width: 90%;
  max-width: 750px;
  height: 90vh;
  background: rgba(20, 20, 30, 0.75);
  border: 1px solid rgba(255, 255, 255, 0.15);
  border-radius: 1rem;

  display: flex;
  flex-direction: column;
  color: #f3f4f6;
  overflow: hidden;
}

.editor-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 1.25rem 1.5rem;
  border-bottom: 1px solid rgba(255, 255, 255, 0.1);
}

.editor-header h2 {
  margin: 0;
  font-size: 1.25rem;
  font-weight: 600;
  letter-spacing: -0.025em;
  color: #fff;
}

.selection-pill {
  margin-left: auto;
  margin-right: 0.75rem;
  padding: 0.2rem 0.6rem;
  border-radius: 999px;
  background: rgba(99, 102, 241, 0.18);
  color: #c7d2fe;
  font-size: 0.75rem;
}

.btn-close {
  background: transparent;
  border: none;
  color: #9ca3af;
  font-size: 1.5rem;
  cursor: pointer;
  padding: 4px;
  line-height: 1;
  transition: color 0.25s;
}

.btn-close:hover {
  color: #f3f4f6;
}

.error-banner,
.discard-banner {
  margin: 0.5rem 1.5rem 0;
  border-radius: 0.375rem;
  font-size: 0.875rem;
}

.error-banner {
  background: rgba(239, 68, 68, 0.2);
  border-left: 4px solid #ef4444;
  color: #fca5a5;
  padding: 0.75rem 1.25rem;
}

.discard-banner {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 1rem;
  background: rgba(234, 179, 8, 0.15);
  border-left: 4px solid #eab308;
  color: #fde68a;
  padding: 0.5rem 0.75rem 0.5rem 1.25rem;
}

.discard-actions {
  display: flex;
  gap: 0.5rem;
  flex-shrink: 0;
}

.editor-list {
  flex: 1;
  padding: 1.5rem;
  overflow-y: auto;
  display: flex;
  flex-direction: column;
  gap: 1rem;
}

.empty-state {
  text-align: center;
  color: #6b7280;
  padding: 3rem 1rem;
  font-size: 0.875rem;
}

.editor-footer {
  display: flex;
  justify-content: space-between;
  align-items: center;
  padding: 1.25rem 1.5rem;
  border-top: 1px solid rgba(255, 255, 255, 0.1);
  background: rgba(0, 0, 0, 0.15);
}

.footer-right {
  display: flex;
  gap: 0.75rem;
}

.btn-primary,
.btn-secondary,
.btn-ghost,
.btn-danger {
  font-family: inherit;
  font-size: 0.875rem;
  font-weight: 500;
  border-radius: 0.5rem;
  padding: 0.5rem 1rem;
  cursor: pointer;
  transition: all 0.25s;
}

.btn-primary {
  background: #6366f1;
  border: 1px solid #6366f1;
  color: #fff;
  box-shadow: 0 4px 12px rgba(99, 102, 241, 0.3);
}

.btn-primary:hover:not(:disabled) {
  background: #4f46e5;
  border-color: #4f46e5;
  box-shadow: 0 4px 16px rgba(99, 102, 241, 0.45);
}

.btn-primary:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}

.btn-secondary {
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.12);
  color: #fff;
}

.btn-secondary:hover {
  background: rgba(255, 255, 255, 0.12);
}

.btn-ghost {
  background: transparent;
  border: 1px solid transparent;
  color: #9ca3af;
}

.btn-ghost:hover {
  color: #fff;
}

.btn-danger {
  background: #ef4444;
  border: 1px solid #ef4444;
  color: #fff;
}

.btn-danger:hover {
  background: #dc2626;
  border-color: #dc2626;
}

.hide-scrollbar::-webkit-scrollbar {
  width: 6px;
}
.hide-scrollbar::-webkit-scrollbar-track {
  background: transparent;
}
.hide-scrollbar::-webkit-scrollbar-thumb {
  background: rgba(255, 255, 255, 0.1);
  border-radius: 3px;
}
.hide-scrollbar::-webkit-scrollbar-thumb:hover {
  background: rgba(255, 255, 255, 0.2);
}
</style>
