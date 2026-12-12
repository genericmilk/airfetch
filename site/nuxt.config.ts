export default defineNuxtConfig({
  compatibilityDate: '2026-12-01',
  devtools: { enabled: false },
  // Keep this single page self-contained when generating static HTML.
  experimental: { payloadExtraction: false },
  vite: { optimizeDeps: { include: ['@phosphor-icons/vue', 'simple-icons'] } },
  css: [
    '@fontsource-variable/dm-sans',
    '@fontsource-variable/outfit',
    '~/assets/main.css',
  ],
  app: {
    head: {
      htmlAttrs: { lang: 'en-GB' },
      title: 'Airfetch | Video and audio downloader for Mac',
      meta: [
        { name: 'description', content: 'Save videos, playlists and audio to your Mac with Airfetch. Paste links, manage your queue and organise downloads into projects.' },
        { name: 'theme-color', content: '#ffe4ed' },
      ],
      link: [{ rel: 'icon', type: 'image/svg+xml', href: '/cloud.svg' }],
    },
  },
})
