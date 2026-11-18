<script setup lang="ts">
defineProps<{
  text: string;
  visible: boolean;
}>();
</script>

<template>
  <div class="tooltip-container" :class="{ visible }">
    {{ text }}
  </div>
</template>

<style>
.tooltip-container {
  position: relative;
  z-index: 9999;
  width: fit-content; /* shrink-to-fit */
  max-width: 1200px;
  padding: 4px 1rem;
  border-radius: 8px;

  background: rgba(0, 0, 0, 0.6);
  box-shadow: 0 8px 32px 0 rgba(31, 38, 135, 0.17);
  color: white;
  font-weight: 500;
  font-size: 18px;

  /* a single line; long names wrap and the overflow is clipped */
  display: -webkit-box;
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 1;
  line-clamp: 1;
  overflow: hidden;
  white-space: normal;
  word-break: break-word;

  /* hidden by default */
  opacity: 0;
  transform: translateY(15px);
  transition: opacity 0.2s ease, transform 0.2s ease;
  pointer-events: none;
}

.tooltip-container.visible {
  opacity: 1;
  transform: translateY(-20px);
}
</style>
