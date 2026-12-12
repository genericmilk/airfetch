<script setup lang="ts">
import {
  PhAppleLogo, PhArrowCircleDown, PhArrowUp, PhArrowUpRight, PhAsterisk,
  PhGithubLogo, PhList, PhPlus, PhX,
} from '@phosphor-icons/vue'
import { siInstagram, siSoundcloud, siTiktok, siTwitch, siVimeo, siYoutube } from 'simple-icons'

const repo = 'https://github.com/genericmilk/airfetch'
const version = '0.2.2'
const installer = `${repo}/releases/download/v${version}/Airfetch_${version}_aarch64.dmg`
const platforms = [siYoutube, siTiktok, siInstagram, siSoundcloud, siVimeo, siTwitch]
const menuOpen = ref(false)
const toggle = ref<HTMLButtonElement>()

function closeMenu() {
  if (menuOpen.value) toggle.value?.focus()
  menuOpen.value = false
}

const steps = [
  ['Copy a link', 'Find a video, track or playlist you want to save and copy its link.'],
  ['Pick video or audio', 'Choose Video for the whole thing, or Audio to take just the soundtrack.'],
  ['Paste and go', 'Hit Paste Link in Airfetch. Your download starts automatically and lands in your project folder.'],
]
</script>

<template>
  <div id="top" @keydown.esc="closeMenu">
    <header class="wrap">
      <a href="#top" class="brand" @click="menuOpen = false">
        <img src="/airfetch.svg" width="196" height="42" alt="Airfetch">
      </a>
      <button
        ref="toggle" class="menu-toggle" aria-controls="navigation"
        :aria-expanded="menuOpen" :aria-label="menuOpen ? 'Close menu' : 'Open menu'"
        @click="menuOpen = !menuOpen"
      >
        <component :is="menuOpen ? PhX : PhList" weight="bold" />
      </button>
      <nav id="navigation" :class="{ open: menuOpen }" @click="menuOpen = false">
        <a href="#screenshots">Screenshots</a>
        <a href="#how">How it works</a>
        <a href="#faq">FAQ</a>
      </nav>
      <a class="github" :href="repo">
        <PhGithubLogo weight="fill" /> GitHub <PhArrowUpRight weight="bold" />
      </a>
    </header>

    <main @click="menuOpen = false">
      <section class="hero wrap" aria-labelledby="tagline">
        <div class="intro">
          <h1 id="tagline">See it.<br><span>Fetch it.</span></h1>
          <p>Download videos and audio from your favourite sites straight to your Mac.</p>
          <div class="actions">
            <a class="download" :href="installer" aria-label="Download for Mac (Apple silicon)">
              <PhAppleLogo weight="fill" /> Download for Mac
            </a>
            <a class="learn" href="#how"><PhArrowCircleDown /> How it works</a>
          </div>
        </div>
        <img class="mascot" src="/fetch.webp" alt="" width="1319" height="1093" fetchpriority="high">
      </section>

      <div class="platforms" aria-label="Supported sites include">
        <div class="wrap">
          <template v-for="(site, index) in platforms" :key="site.slug">
            <PhAsterisk v-if="index" weight="bold" aria-hidden="true" />
            <span :class="site.slug">
              <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true"><path :d="site.path" /></svg>
              {{ site.title }}
            </span>
          </template>
        </div>
      </div>

      <Screenshots />

      <section id="how" class="wrap section">
        <h2>How it works<span>.</span></h2>
        <ol>
          <li v-for="([title, copy], index) in steps" :key="title">
            <span class="number">{{ index + 1 }}</span>
            <h3>{{ title }}</h3>
            <p>{{ copy }}</p>
          </li>
        </ol>
      </section>

      <section id="faq" class="wrap section">
        <h2>Questions<span>?</span></h2>
        <div class="questions">
          <details>
            <summary>Which Macs can run Airfetch? <PhPlus weight="bold" /></summary>
            <p>The current download is for Macs with Apple silicon. Open About This Mac from the Apple menu to check your chip.</p>
          </details>
          <details>
            <summary>Which sites can I download from? <PhPlus weight="bold" /></summary>
            <p>Airfetch uses yt-dlp, which supports YouTube, Vimeo, SoundCloud and many more. Check the <a href="https://github.com/yt-dlp/yt-dlp/blob/master/supportedsites.md">full site list</a> for details. Only save content you have permission to download.</p>
          </details>
          <details>
            <summary>Can I download a whole playlist? <PhPlus weight="bold" /></summary>
            <p>Yes. Turn on playlist downloads in Settings, then paste a playlist link. You can also paste several links at once, one per line.</p>
          </details>
          <details>
            <summary>Can I save just the audio? <PhPlus weight="bold" /></summary>
            <p>Choose Audio in the toolbar before you paste your link. In Settings, open Downloads to choose a file type like MP3 and add cover art.</p>
          </details>
          <details>
            <summary>Where do my downloads go? <PhPlus weight="bold" /></summary>
            <p>Each project has its own folder. Click the folder icon in the toolbar to open the current one in Finder.</p>
          </details>
        </div>
      </section>
    </main>

    <footer class="wrap">
      <a href="#top" class="brand"><img src="/airfetch.svg" width="156" height="33" alt="Airfetch"></a>
      <a :href="repo + '/releases'">Releases <PhArrowUpRight weight="bold" /></a>
      <a :href="repo + '/issues'">Report an issue <PhArrowUpRight weight="bold" /></a>
      <a href="#top" class="back" aria-label="Back to top"><PhArrowUp weight="bold" /></a>
    </footer>
  </div>
</template>
