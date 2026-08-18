<script setup>
import { computed, ref, shallowRef, onMounted, onBeforeUnmount } from 'vue';
import JobRow from './JobRow.vue';
import HistoryRow from './HistoryRow.vue';
import { activeJobs, filteredHistory, ui } from '../store.js';

// ── Virtualised list ───────────────────────────────────────────────────────
// The combined active-jobs + history list can run to thousands of rows and we
// don't paginate, so rendering every row would mount thousands of Vue
// components and DOM subtrees on the main thread. Instead we render only the
// rows in (and just around) the viewport and reserve the full scroll height
// with a spacer, so the scrollbar and scroll position stay correct.
//
// This relies on every .row-card being a fixed height: the 72px thumbnail
// plus 14px padding top/bottom and 1px borders == 102px, enforced in
// styles.css (`.row-card { height: 102px }`). Rows are separated by a 10px
// flex gap, giving a constant stride of 112px.
const ROW_H = 102;
const GAP = 10;
const STRIDE = ROW_H + GAP;
const PAD_TOP = 4;       // .rows padding-top, baked into the offset math
const PAD_BOTTOM = 24;   // .rows padding-bottom
const OVERSCAN = 6;      // rows rendered beyond each edge to hide scroll seams

const showNoSearchResults = computed(() =>
  ui.searchText && filteredHistory.value.length === 0 && activeJobs.value.length === 0
);

// One flat list, jobs first then history, each tagged so the template knows
// which component to mount. Keyed by id so Vue reuses DOM as the window slides.
const rows = computed(() => {
  const out = [];
  for (const job of activeJobs.value) out.push({ type: 'job', id: job.id, data: job });
  for (const item of filteredHistory.value) out.push({ type: 'history', id: item.id, data: item });
  return out;
});

const scrollEl = shallowRef(null);
const scrollTop = ref(0);
const viewportH = ref(0);

const totalHeight = computed(() => {
  const n = rows.value.length;
  if (n === 0) return 0;
  return PAD_TOP + n * ROW_H + (n - 1) * GAP + PAD_BOTTOM;
});

const startIndex = computed(() =>
  Math.max(0, Math.floor((scrollTop.value - PAD_TOP) / STRIDE) - OVERSCAN)
);
const endIndex = computed(() =>
  Math.min(rows.value.length,
    Math.ceil((scrollTop.value + viewportH.value - PAD_TOP) / STRIDE) + OVERSCAN)
);
const visibleRows = computed(() => rows.value.slice(startIndex.value, endIndex.value));
const offsetTop = computed(() => PAD_TOP + startIndex.value * STRIDE);

let raf = 0;
function onScroll() {
  // Coalesce scroll events to one read per frame — reading scrollTop is cheap
  // but re-running the slice computeds 100+ times per gesture isn't.
  if (raf) return;
  raf = requestAnimationFrame(() => {
    raf = 0;
    if (scrollEl.value) scrollTop.value = scrollEl.value.scrollTop;
  });
}

let resizeObs = null;
function measureViewport() {
  if (scrollEl.value) viewportH.value = scrollEl.value.clientHeight;
}

onMounted(() => {
  // #page is the scroll container (App.vue's <main>); the rows render inside it.
  const el = document.getElementById('page');
  scrollEl.value = el;
  if (!el) { viewportH.value = window.innerHeight; return; }
  scrollTop.value = el.scrollTop;
  measureViewport();
  el.addEventListener('scroll', onScroll, { passive: true });
  if (typeof ResizeObserver !== 'undefined') {
    resizeObs = new ResizeObserver(measureViewport);
    resizeObs.observe(el);
  }
});

onBeforeUnmount(() => {
  if (scrollEl.value) scrollEl.value.removeEventListener('scroll', onScroll);
  if (resizeObs) resizeObs.disconnect();
  if (raf) cancelAnimationFrame(raf);
});
</script>

<template>
  <div v-if="showNoSearchResults" class="rows">
    <div class="empty-state">
      <h3>No results for "{{ ui.searchText }}"</h3>
    </div>
  </div>

  <div v-else class="rows-spacer" :style="{ height: totalHeight + 'px' }">
    <div class="rows rows-windowed" :style="{ transform: `translateY(${offsetTop}px)` }">
      <template v-for="row in visibleRows" :key="row.id">
        <JobRow v-if="row.type === 'job'" :job="row.data" />
        <HistoryRow v-else :item="row.data" />
      </template>
    </div>
  </div>
</template>
