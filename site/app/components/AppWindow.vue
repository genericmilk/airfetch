<script setup lang="ts">
defineProps<{ screen: { id: string, alt: string } }>()
</script>

<template>
  <span class="window" :class="{ settings: screen.id === 'audio' }">
    <img
      :src="'/screens/' + screen.id + '.webp'" width="1800" height="1152"
      :alt="screen.alt" loading="lazy"
    >
  </span>
</template>

<style scoped>
.window {
  display: block;
  position: relative;
  container-type: inline-size;
  overflow: hidden;
  border-radius: inherit;
}

/* Scale the traffic lights with the 900-point wide app window. */
.window::after {
  content: "";
  position: absolute;
  left: 1.78%;
  top: 4.86%;
  transform: translateY(-50%);
  width: 1.34%;
  aspect-ratio: 1;
  border-radius: 50%;
  background: #ff5f57;
  box-shadow: 2.22cqw 0 #febc2e, 4.44cqw 0 #28c840;
}

/* The settings sheet has its own inset title bar. */
.settings::after {
  left: 3.33%;
  top: 2.95%;
}
</style>
