<script setup lang="ts">
import { PhArrowsOutSimple, PhFolderOpen, PhMusicNotes, PhQueue, PhX } from '@phosphor-icons/vue'

const screens = [
  {
    id: 'main', title: 'Download queue', icon: PhQueue,
    copy: 'Pause, resume and check progress on all your downloads in one place.',
    alt: 'Airfetch showing an active video, a paused session and two finished downloads.',
  },
  {
    id: 'audio', title: 'Audio only', icon: PhMusicNotes,
    copy: 'Save a soundtrack as an MP3, complete with cover art and artist details.',
    alt: 'Download settings with Audio only selected and options for file type and cover art.',
  },
  {
    id: 'projects', title: 'Projects', icon: PhFolderOpen,
    copy: 'Keep travel films and live sessions in separate folders, each with its own history.',
    alt: 'Project switcher with separate folders for live sessions, travel films and videos to watch later.',
  },
]
const selected = ref(0)
const current = computed(() => screens[selected.value]!)
const viewer = ref<HTMLDialogElement>()
</script>

<template>
  <section id="screenshots" aria-labelledby="gallery-title">
    <div class="wrap section gallery">
      <h2 id="gallery-title">Take a peek<span>.</span></h2>
      <div class="choices" role="group" aria-label="App screenshots">
        <button
          v-for="(screen, index) in screens" :key="screen.id"
          :aria-pressed="selected === index" @click="selected = index"
        >
          <component :is="screen.icon" weight="bold" />
          {{ screen.title }}
        </button>
      </div>
      <button class="preview" :aria-label="'Enlarge ' + current.title + ' screenshot'" @click="viewer?.showModal()">
        <AppWindow :key="current.id" :screen="current" />
        <PhArrowsOutSimple weight="bold" />
      </button>
      <p aria-live="polite">{{ current.copy }}</p>
    </div>

    <dialog ref="viewer" :aria-label="current.title" @click.self="viewer?.close()">
      <button aria-label="Close screenshot" autofocus @click="viewer?.close()"><PhX weight="bold" /></button>
      <div class="zoom"><AppWindow :screen="current" /></div>
    </dialog>
  </section>
</template>
