<script setup>
import { ref, watch, onMounted, onBeforeUnmount } from 'vue';
import { api } from '../store.js';

const props = defineProps({ profile: { type: String, default: '' } });
const access = ref(null);
let request = 0;
async function refresh() {
  const current = ++request;
  try {
    const result = await api.safariCookieAccess(props.profile);
    if (current === request) access.value = result;
  } catch {
    if (current === request) access.value = { status: 'error', message: 'Could not check Safari access. Try again.' };
  }
}
watch(() => props.profile, refresh, { immediate: true });
onMounted(() => window.addEventListener('focus', refresh));
onBeforeUnmount(() => { request++; window.removeEventListener('focus', refresh); });
</script>

<template>
  <div v-if="access && access.status !== 'ready'" class="safari-access" role="status">
    <p class="hint">{{ access.message }} Public videos can still download.</p>
    <button v-if="access.status === 'denied'" @click="api.openFullDiskAccess()">Open System Settings…</button>
    <button @click="refresh">Check again</button>
  </div>
</template>
