<script setup>
import { computed, nextTick, ref, watch } from 'vue';
import Icon from './Icon.vue';
import IconBtn from './IconBtn.vue';
import { state, ui, api, activeProject } from '../store.js';

const menuEl = ref(null);
const editingId = ref(null);
const editName = ref('');
// Plain variable, not a ref: refs inside v-for collect into an array, so a
// callback ref captures the single visible rename input instead.
let editBox = null;

const projects = computed(() => state.projects || []);
const activeIdx = computed(() => Math.max(0, projects.value.findIndex(p => p.id === state.activeProjectId)));
const canDelete = computed(() => projects.value.length > 1);

function toggle() {
  ui.projectMenuOpen = !ui.projectMenuOpen;
  editingId.value = null;
}

function close() {
  ui.projectMenuOpen = false;
  editingId.value = null;
}

async function switchTo(id) {
  if (id === state.activeProjectId) { close(); return; }
  editingId.value = null;
  await api.switchProject(id);
  close();
}

async function create() {
  const id = await api.createProject(`Project ${projects.value.length + 1}`);
  if (!id) return;
  // Wait a tick so the state broadcast delivers the new project first.
  await nextTick();
  const p = projects.value.find(x => x.id === id) || { id, name: '' };
  startRename(p);
}

function startRename(p) {
  editingId.value = p.id;
  editName.value = p.name;
  nextTick(() => { editBox?.focus?.(); editBox?.select?.(); });
}

async function commitRename(p) {
  const clean = (editName.value || '').trim().replace(/[\\/]/g, '').slice(0, 60);
  editingId.value = null;
  if (clean && clean !== p.name) await api.renameProject(p.id, clean);
}

function cancelRename() {
  editingId.value = null;
}

function remove(p) {
  api.deleteProject(p.id);
}

function shortcutLabel(i) {
  if (i > 8) return '';
  return state.platform === 'darwin' ? `⌘${i + 1}` : `Ctrl+${i + 1}`;
}

// Close on outside click / Escape — the trigger button stop-propagates so
// its own click doesn't immediately close the menu.
function onWindowClick(e) {
  if (!ui.projectMenuOpen) return;
  if (menuEl.value?.contains(e.target)) return;
  close();
}
function onKey(e) {
  if (e.key === 'Escape' && ui.projectMenuOpen && !editingId.value) close();
}

watch(() => ui.projectMenuOpen, open => {
  if (open) {
    window.addEventListener('click', onWindowClick);
    window.addEventListener('keydown', onKey);
  } else {
    window.removeEventListener('click', onWindowClick);
    window.removeEventListener('keydown', onKey);
  }
});
</script>

<template>
  <div class="project-switcher">
    <button class="project-trigger" :title="`Switch project (${state.platform === 'darwin' ? '⌘1–9' : 'Ctrl+1–9'})`" @click.stop="toggle">
      <span class="project-name">{{ activeProject?.name || '…' }}</span>
      <span class="project-idx">{{ activeIdx + 1 }}/{{ projects.length }}</span>
      <span class="inline-icon"><Icon name="chevron" :size="14" /></span>
    </button>
    <div v-if="ui.projectMenuOpen" ref="menuEl" class="project-menu" @click.stop>
      <div v-for="(p, i) in projects" :key="p.id" class="project-row" :class="{ active: p.id === state.activeProjectId }">
        <button v-if="editingId !== p.id" class="project-select" @click="switchTo(p.id)">
          <span class="project-check"><Icon v-if="p.id === state.activeProjectId" name="check" :size="13" /></span>
          <span class="project-label">
            <span class="project-row-name">{{ p.name }}</span>
            <span class="project-sub">{{ p.jobCount > 0 ? `${p.jobCount} active · ` : '' }}{{ p.historyCount }} items · {{ p.outputDirectory }}</span>
          </span>
          <span v-if="shortcutLabel(i)" class="project-shortcut">{{ shortcutLabel(i) }}</span>
        </button>
        <div v-else class="project-rename">
          <input
            :ref="(el) => { if (el) editBox = el; }"
            v-model="editName"
            type="text"
            maxlength="60"
            @keydown.enter="commitRename(p)"
            @keydown.escape="cancelRename"
            @click.stop
          />
          <IconBtn icon="check" small title="Rename" @click="commitRename(p)" />
        </div>
        <template v-if="editingId !== p.id">
          <IconBtn icon="pencil" small plain title="Rename project" @click="startRename(p)" />
          <IconBtn v-if="canDelete" icon="x" small plain title="Delete project" @click="remove(p)" />
        </template>
      </div>
      <hr />
      <button class="project-new" @click="create">
        <span class="inline-icon"><Icon name="plus" :size="14" /></span>
        <span>New project</span>
      </button>
    </div>
  </div>
</template>
