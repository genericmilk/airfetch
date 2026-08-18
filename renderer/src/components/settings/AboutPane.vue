<script setup>
import { computed } from 'vue';
import { state, api } from '../../store.js';
import appIcon from '../../assets/app-icon.png';

const upd = computed(() => state.appUpdate || {});
const status = computed(() => upd.value.status);
const checking = computed(() => status.value === 'checking');
const downloading = computed(() => status.value === 'downloading');
const downloaded = computed(() => status.value === 'downloaded');
const upToDate = computed(() => status.value === 'up-to-date');
const errored = computed(() => status.value === 'error');
const busy = computed(() => checking.value || downloading.value);

const percent = computed(() => Math.round(upd.value.progress?.percent || 0));

const statusLabel = computed(() => {
  if (checking.value) return 'Checking…';
  if (downloading.value) return `Downloading v${upd.value.latestVersion}… ${percent.value}%`;
  if (downloaded.value) return `v${upd.value.latestVersion} downloaded — restart to install`;
  if (upToDate.value) return `You're on the latest version`;
  if (errored.value) return `Couldn't update: ${upd.value.error}`;
  return '';
});

const checkLabel = computed(() => {
  if (checking.value) return 'Checking…';
  if (downloading.value) return 'Downloading…';
  return 'Check for updates';
});
</script>

<template>
  <section>
    <div class="about">
      <img class="app-icon" :src="appIcon" alt="" aria-hidden="true" />
      <h1>Airfetch</h1>
      <p class="hint">Cross-platform video & audio downloader.</p>
      <div class="kv"><span>App version</span><code>{{ upd.currentVersion || '—' }}</code></div>
      <div class="kv"><span>Engine</span><code>{{ state.ytdlpPath || '—' }}</code></div>
      <div class="kv"><span>Engine version</span><code>{{ state.ytdlpVersion || '—' }}</code></div>
      <div class="kv"><span>Platform</span><code>{{ state.platform }}</code></div>

      <div class="update-row">
        <button :disabled="busy" @click="api.checkAppUpdate()">
          {{ checkLabel }}
        </button>
        <button v-if="downloaded" class="primary" @click="api.installAppUpdate()">
          Restart and install v{{ upd.latestVersion }}
        </button>
        <span
          v-if="statusLabel"
          class="update-status"
          :class="{
            'is-available': downloading || downloaded,
            'is-error': errored,
          }"
        >{{ statusLabel }}</span>
      </div>

    </div>
  </section>
</template>
