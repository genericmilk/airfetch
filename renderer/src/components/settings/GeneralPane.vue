<script setup>
import SettingsRow from './SettingsRow.vue';
import Toggle from '../Toggle.vue';
import { state, api, activeProject } from '../../store.js';
import { bindDefault, bindPref } from '../../bindings.js';

const outputTemplate = bindDefault('outputTemplate');
const restrictFilenames = bindDefault('restrictFilenames');
const downloadPlaylist = bindDefault('downloadPlaylist');
const playlistItems = bindDefault('playlistItems');
const notifyOnComplete = bindPref('notifyOnComplete');

async function chooseFolder() {
  const p = await api.chooseFolder(activeProject.value?.outputDirectory);
  if (p && activeProject.value) api.setProjectFolder(activeProject.value.id, p);
}
</script>

<template>
  <section>
    <SettingsRow label="Folder">
      <code>{{ activeProject?.outputDirectory || '—' }}</code>
      <button @click="chooseFolder">Choose…</button>
    </SettingsRow>
    <p class="hint">Each project keeps its own download folder. Switch projects from the titlebar.</p>
    <SettingsRow label="Template">
      <input v-model="outputTemplate" type="text" class="mono" />
    </SettingsRow>
    <SettingsRow>
      <Toggle v-model="restrictFilenames" label="Restrict filenames to ASCII" />
    </SettingsRow>

    <h3>Notifications</h3>
    <SettingsRow>
      <Toggle v-model="notifyOnComplete" label="Notify when a download finishes" />
    </SettingsRow>
    <p class="hint">Click the notification to reveal the file in {{ state.platform === 'win32' ? 'Explorer' : (state.platform === 'darwin' ? 'Finder' : 'your file manager') }}.</p>

    <h3>Playlists</h3>
    <SettingsRow>
      <Toggle v-model="downloadPlaylist" label="Download entire playlist when URL has one" />
    </SettingsRow>
    <SettingsRow label="Items">
      <input
        v-model="playlistItems"
        type="text"
        placeholder="1-3,7 or -5::"
        :disabled="!state.prefs.defaults.downloadPlaylist"
      />
    </SettingsRow>
    <p class="hint">When off, only the single video referenced by the URL is downloaded — the playlist is ignored.</p>
  </section>
</template>
