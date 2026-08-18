<script setup>
import { computed } from 'vue';
import Icon from './Icon.vue';
import IconBtn from './IconBtn.vue';
import { state, api } from '../store.js';

const upd = computed(() => state.appUpdate || {});
const status = computed(() => upd.value.status);
const dismissed = computed(() => !!upd.value.dismissed);

const show = computed(() =>
  !dismissed.value && (status.value === 'downloading' || status.value === 'downloaded')
);
const latest = computed(() => upd.value.latestVersion || '');
const percent = computed(() => Math.round(upd.value.progress?.percent || 0));

const title = computed(() => {
  if (status.value === 'downloaded') return `Airfetch v${latest.value} is ready to install`;
  return `Downloading Airfetch v${latest.value}…`;
});
const sub = computed(() => {
  if (status.value === 'downloaded') return 'Restart Airfetch to apply the update.';
  return `${percent.value}%`;
});
</script>

<template>
  <div v-if="show" id="update-banner">
    <span class="inline-icon"><Icon name="download" /></span>
    <div class="update-body">
      <div class="update-title">{{ title }}</div>
      <div class="update-sub">{{ sub }}</div>
    </div>
    <button
      v-if="status === 'downloaded'"
      class="primary small"
      @click="api.installAppUpdate()"
    >Restart now</button>
    <IconBtn icon="x" small plain title="Dismiss" @click="api.dismissAppUpdate()" />
  </div>
</template>
