<script setup>
import { computed, onMounted, onBeforeUnmount } from 'vue';
import ToolBar from './components/ToolBar.vue';
import ErrorBanner from './components/ErrorBanner.vue';
import UpdateBanner from './components/UpdateBanner.vue';
import HistoryHeader from './components/HistoryHeader.vue';
import RowsList from './components/RowsList.vue';
import EmptyState from './components/EmptyState.vue';
import ContextMenu from './components/ContextMenu.vue';
import OnboardingSheet from './components/onboarding/OnboardingSheet.vue';
import SettingsSheet from './components/settings/SettingsSheet.vue';
import { state, ui, api, activeJobs, filteredHistory, closeContextMenu } from './store.js';

const hasAny = computed(() =>
  activeJobs.value.length > 0 || filteredHistory.value.length > 0
);

async function pasteAndDownload() {
  const text = await api.readClipboard();
  if (!text) return;
  const urls = text.split(/[\n\r]+/).map(s => s.trim()).filter(Boolean);
  if (urls.length === 0) return;
  await api.startMultiple(urls);
}

function onKeyDown(e) {
  const cmd = e.metaKey || e.ctrlKey;
  if (cmd && e.key.toLowerCase() === 'v') {
    const t = e.target;
    if (!t || (t.tagName !== 'INPUT' && t.tagName !== 'TEXTAREA' && !t.isContentEditable)) {
      e.preventDefault();
      pasteAndDownload();
    }
  }
  // ⌘1–⌘9 switches projects. Explicitly ignore when typing — unlike ⌘V
  // there's no input-safe interpretation, so typing a digit must win.
  if (cmd && /^[1-9]$/.test(e.key)) {
    const t = e.target;
    const typing = t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA' || t.isContentEditable);
    if (!typing) {
      const idx = parseInt(e.key, 10) - 1;
      const p = (state.projects || [])[idx];
      if (p && p.id !== state.activeProjectId) {
        e.preventDefault();
        api.switchProject(p.id);
      }
    }
  }
  if (cmd && e.key === ',') {
    e.preventDefault();
    ui.settingsOpen = true;
  }
  if (e.key === 'Escape') {
    if (ui.settingsOpen) ui.settingsOpen = false;
    closeContextMenu();
  }
}

onMounted(() => window.addEventListener('keydown', onKeyDown));
onBeforeUnmount(() => window.removeEventListener('keydown', onKeyDown));
</script>

<template>
  <div>
    <ToolBar />
    <UpdateBanner />
    <ErrorBanner />
    <HistoryHeader v-if="hasAny" />
    <main id="page">
      <RowsList v-if="hasAny" />
      <EmptyState v-else />
    </main>
    <OnboardingSheet />
    <SettingsSheet />
    <ContextMenu />
  </div>
</template>
