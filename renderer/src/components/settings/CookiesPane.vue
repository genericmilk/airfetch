<script setup>
import SettingsRow from './SettingsRow.vue';
import SafariAccess from '../SafariAccess.vue';
import { state, ui, api } from '../../store.js';
import { bindPref, bindDefault } from '../../bindings.js';
import { SELECTABLE_BROWSERS } from '../../constants.js';

const cookiesBrowser = bindPref('cookiesBrowser');
const cookiesProfile = bindPref('cookiesProfile');
const cookiesFile = bindDefault('cookiesFile');

async function pickProfile() {
  const p = cookiesBrowser.value === 'safari'
    ? await api.chooseFile([{ name: 'Safari cookies', extensions: ['binarycookies'] }])
    : await api.chooseFolder();
  if (p) api.setPrefs({ cookiesProfile: p });
}
async function pickFile() {
  const p = await api.chooseFile();
  if (p) api.setDefaults({ cookiesFile: p });
}
function rerunOnboarding() {
  ui.onboardingPhase = state.ytdlpManagedInstalled ? 'browser' : 'install';
  ui.onboardingSelection = state.prefs.cookiesBrowser;
  ui.settingsOpen = false;
  api.setPrefs({ onboardingCompleted: false });
}

const browserLabel = id => state.browsers.find(b => b.id === id)?.label || id;
</script>

<template>
  <section>
    <p class="hint">
      Choose the browser you're signed in with to download videos that require an account.
    </p>
    <SettingsRow label="Browser">
      <select v-model="cookiesBrowser">
        <option v-for="id in SELECTABLE_BROWSERS" :key="id" :value="id">
          {{ browserLabel(id) }}
        </option>
      </select>
    </SettingsRow>
    <SettingsRow :label="cookiesBrowser === 'safari' ? 'Cookies path' : 'Profile'">
      <input v-model="cookiesProfile" type="text" :placeholder="cookiesBrowser === 'safari' ? 'Default Safari cookies' : 'Profile name or full path'" />
      <button @click="pickProfile">Choose…</button>
    </SettingsRow>
    <SafariAccess v-if="cookiesBrowser === 'safari'" :profile="cookiesProfile" />
    <SettingsRow>
      <button @click="rerunOnboarding">Re-run onboarding…</button>
    </SettingsRow>

    <h3>Cookies file (optional)</h3>
    <SettingsRow label="File">
      <code>{{ state.prefs.defaults.cookiesFile || '—' }}</code>
      <button v-if="state.prefs.defaults.cookiesFile" @click="cookiesFile = null">Clear</button>
      <button @click="pickFile">Choose…</button>
    </SettingsRow>
    <p class="hint">Layered on top of the browser selection. Handy for exported cookies.txt files.</p>
  </section>
</template>
