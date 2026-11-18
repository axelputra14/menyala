<script setup lang="ts">
import { convertFileSrc } from "@tauri-apps/api/core";
import { open } from "@tauri-apps/plugin-dialog";
import type { AppEntry } from "../types/app";

// `app` is the editor's working copy, so the inputs edit its fields in place
const props = defineProps<{
  app: AppEntry;
  canMoveUp: boolean;
  canMoveDown: boolean;
  /** picked for a multi-drag */
  selected: boolean;
  /** selected, while another selected card is being dragged */
  companion: boolean;
  /** size of the group being dragged with this card, or 0 when it isn't leading one */
  groupCount: number;
}>();

const emit = defineEmits<{
  move: [direction: -1 | 1];
  remove: [];
}>();

async function browseForExe() {
  try {
    const file = await open({
      multiple: false,
      directory: false,
      title: "Select executable file",
      filters: [{ name: "Executables", extensions: ["exe", "bat"] }],
    });
    // null means the user cancelled the dialog, so keep the existing path
    if (file) {
      props.app.exe = file;
      // old icon belongs to the previous exe; refresh_apps resolves the new one on save
      props.app.icon = null;
    }
  } catch (error) {
    console.error("Error selecting file:", error);
  }
}
</script>

<template>
  <div
    class="app-edit-card"
    :data-id="app.id"
    :class="{ 'is-selected': selected, 'is-companion': companion }"
  >
    <span v-if="groupCount > 0" class="group-badge">{{ groupCount }}</span>

    <div class="card-left">
      <div
        class="drag-handle"
        title="Drag to reorder · Ctrl/Shift+click to select several"
      >
        <svg
          xmlns="http://www.w3.org/2000/svg"
          width="10"
          height="16"
          viewBox="0 0 10 16"
          aria-hidden="true"
        >
          <g fill="currentColor">
            <circle cx="2" cy="2" r="1.5" />
            <circle cx="8" cy="2" r="1.5" />
            <circle cx="2" cy="8" r="1.5" />
            <circle cx="8" cy="8" r="1.5" />
            <circle cx="2" cy="14" r="1.5" />
            <circle cx="8" cy="14" r="1.5" />
          </g>
        </svg>
      </div>
      <div class="reorder-controls">
        <button
          class="btn-arrow"
          :disabled="!canMoveUp"
          title="Move Up"
          @click="emit('move', -1)"
        >
          ▲
        </button>
        <button
          class="btn-arrow"
          :disabled="!canMoveDown"
          title="Move Down"
          @click="emit('move', 1)"
        >
          ▼
        </button>
      </div>
      <img
        class="card-icon"
        :src="app.icon ? convertFileSrc(app.icon) : '/tauri.svg'"
        alt=""
      />
    </div>

    <div class="card-inputs">
      <div class="input-row">
        <div class="input-group">
          <label :for="`${app.id}-name`">Name</label>
          <input
            :id="`${app.id}-name`"
            v-model="app.name"
            type="text"
            placeholder="e.g. VS Code"
          />
        </div>
        <div class="input-group">
          <label :for="`${app.id}-publisher`">Publisher</label>
          <input
            :id="`${app.id}-publisher`"
            v-model="app.publisher"
            type="text"
            placeholder="e.g. Microsoft"
          />
        </div>
      </div>
      <div class="input-group full-width">
        <label :for="`${app.id}-exe`">Executable Path</label>
        <div class="path-row">
          <input
            :id="`${app.id}-exe`"
            v-model="app.exe"
            type="text"
            placeholder="C:\Path\to\app.exe"
          />
          <button
            type="button"
            class="btn-browse"
            title="Browse for executable"
            aria-label="Browse for executable"
            @click="browseForExe"
          >
            <svg
              xmlns="http://www.w3.org/2000/svg"
              width="1em"
              height="1em"
              viewBox="0 0 36 36"
              aria-hidden="true"
            >
              <path
                fill="currentColor"
                d="M35.32 13.74a1.71 1.71 0 0 0-1.45-.74h-22.7a2.59 2.59 0 0 0-2.25 1.52a1 1 0 0 0 0 .14L6 25V7h6.49l2.61 3.59a1 1 0 0 0 .81.41H32a2 2 0 0 0-2-2H16.42l-2.31-3.18A2 2 0 0 0 12.49 5H6a2 2 0 0 0-2 2v22.69A1.37 1.37 0 0 0 5.41 31h24.93a1 1 0 0 0 1-.72l4.19-15.1a1.64 1.64 0 0 0-.21-1.44"
              />
            </svg>
          </button>
        </div>
      </div>
    </div>

    <div class="card-actions">
      <button
        class="btn-delete"
        title="Remove application"
        @click="emit('remove')"
      >
        Delete
      </button>
    </div>
  </div>
</template>

<style scoped>
.app-edit-card {
  position: relative; /* anchors the group badge */
  display: flex;
  align-items: stretch;
  gap: 1rem;
  padding: 1rem;
  background: rgba(255, 255, 255, 0.04);
  border: 1px solid rgba(255, 255, 255, 0.08);
  border-radius: 0.75rem;
  user-select: none; /* Shift+click selects cards, not text */
  transition:
    background 0.25s,
    border-color 0.25s;
}

.app-edit-card:hover {
  background: rgba(255, 255, 255, 0.07);
  border-color: rgba(255, 255, 255, 0.15);
}

.app-edit-card input {
  user-select: text;
}

.app-edit-card.is-selected {
  background: rgba(99, 102, 241, 0.12);
  border-color: rgba(99, 102, 241, 0.6);
}

/* other selected cards while one of them is dragged; they join it on drop */
.app-edit-card.is-companion {
  opacity: 0.35;
}

/* the card's slot in the list while it is being dragged (class added by Sortable) */
.app-edit-card.drag-placeholder {
  opacity: 0.3;
  border-style: dashed;
  border-color: rgba(99, 102, 241, 0.7);
}

/* the copy that follows the cursor (class added by Sortable) */
.app-edit-card.drag-floating {
  opacity: 0.95 !important;
  background: rgba(30, 30, 45, 0.95);
  border-color: rgba(99, 102, 241, 0.7);
  box-shadow: 0 12px 32px rgba(0, 0, 0, 0.5);
}

.group-badge {
  position: absolute;
  top: -8px;
  right: -8px;
  min-width: 22px;
  height: 22px;
  padding: 0 6px;
  border-radius: 11px;
  background: #6366f1;
  color: #fff;
  font-size: 0.75rem;
  font-weight: 600;
  display: flex;
  align-items: center;
  justify-content: center;
  box-shadow: 0 2px 8px rgba(99, 102, 241, 0.5);
}

.card-left {
  display: flex;
  align-items: center;
  gap: 0.75rem;
}

.drag-handle {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 32px;
  border-radius: 4px;
  color: #6b7280;
  cursor: grab;
  transition:
    background 0.25s,
    color 0.25s;
}

.drag-handle:hover {
  background: rgba(255, 255, 255, 0.08);
  color: #f3f4f6;
}

.drag-handle:active {
  cursor: grabbing;
}

.reorder-controls {
  display: flex;
  flex-direction: column;
  gap: 4px;
}

.btn-arrow {
  background: rgba(255, 255, 255, 0.05);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 4px;
  color: #9ca3af;
  font-size: 0.65rem;
  width: 24px;
  height: 24px;
  display: flex;
  align-items: center;
  justify-content: center;
  cursor: pointer;
  transition: all 0.25s;
}

.btn-arrow:hover:not(:disabled) {
  background: rgba(255, 255, 255, 0.15);
  color: #fff;
}

.btn-arrow:disabled {
  opacity: 0.3;
  cursor: not-allowed;
}

.card-icon {
  width: 40px;
  height: 40px;
  object-fit: contain;
  flex-shrink: 0;
}

.card-inputs {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.75rem;
}

.input-row {
  display: flex;
  gap: 0.75rem;
}

.input-group {
  flex: 1;
  display: flex;
  flex-direction: column;
  gap: 0.25rem;
}

.input-group.full-width {
  flex: none;
  width: 100%;
}

.input-group label {
  font-size: 0.75rem;
  font-weight: 500;
  color: #9ca3af;
}

.input-group input {
  background: rgba(0, 0, 0, 0.3);
  border: 1px solid rgba(255, 255, 255, 0.1);
  border-radius: 0.375rem;
  padding: 0.5rem 0.75rem;
  color: #fff;
  font-family: inherit;
  font-size: 0.875rem;
  transition:
    border-color 0.25s,
    box-shadow 0.25s;
}

.input-group input:focus {
  outline: none;
  border-color: rgba(99, 102, 241, 0.6);
  box-shadow: 0 0 0 2px rgba(99, 102, 241, 0.2);
}

.path-row {
  display: flex;
  gap: 0.5rem;
}

.path-row input {
  flex: 1;
  min-width: 0;
}

.btn-browse {
  flex-shrink: 0;
  width: 2.25rem;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(255, 255, 255, 0.06);
  border: 1px solid rgba(255, 255, 255, 0.12);
  border-radius: 0.375rem;
  color: #9ca3af;
  font-size: 1rem;
  cursor: pointer;
  transition:
    background 0.25s,
    color 0.25s;
}

.btn-browse:hover {
  background: rgba(255, 255, 255, 0.12);
  color: #fff;
}

.card-actions {
  display: flex;
  align-items: center;
}

.btn-delete {
  background: rgba(239, 68, 68, 0.15);
  border: 1px solid rgba(239, 68, 68, 0.3);
  color: #fca5a5;
  border-radius: 0.375rem;
  padding: 0.5rem 0.75rem;
  font-size: 0.825rem;
  cursor: pointer;
  transition: all 0.25s;
}

.btn-delete:hover {
  background: #ef4444;
  color: #fff;
  border-color: #ef4444;
}
</style>
