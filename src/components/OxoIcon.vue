<script setup lang="ts">
export type OxoIconName =
  | 'brand'
  | 'translate-region'
  | 'capture'
  | 'table'
  | 'doc'
  | 'paste'
  | 'image'
  | 'zoom-in'
  | 'zoom-out'
  | 'copy'
  | 'copy-image'
  | 'crop'
  | 'translate'
  | 'swap'
  | 'refresh'
  | 'star'
  | 'history'
  | 'settings'
  | 'sun'
  | 'moon'
  | 'glass'
  | 'bilingual'
  | 'backdrop'
  | 'eye'
  | 'watch'
  | 'ghost'
  | 'pin'
  | 'send-out'
  | 'grip'
  | 'trash'
  | 'download'
  | 'merge-right'
  | 'merge-down'
  | 'split'
  | 'plus'
  | 'minus'
  | 'minimize'
  | 'close'
  | 'alert'
  | 'bolt'
  | 'check'
  | 'file-text'

withDefaults(
  defineProps<{
    name: OxoIconName
    size?: number
    filled?: boolean
    label?: string
  }>(),
  {
    size: 16,
    filled: false,
    label: '',
  },
)
</script>

<template>
  <svg
    class="oxo-icon"
    :width="size"
    :height="size"
    viewBox="0 0 20 20"
    fill="none"
    stroke="currentColor"
    stroke-width="1.5"
    stroke-linecap="round"
    stroke-linejoin="round"
    :aria-hidden="label ? undefined : 'true'"
    :role="label ? 'img' : undefined"
    :aria-label="label || undefined"
  >
    <!-- Brand Optical Rangefinder Emblem -->
    <template v-if="name === 'brand'">
      <rect x="2.5" y="2.5" width="15" height="15" rx="4" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <path d="M5.5 2.5H4a1.5 1.5 0 0 0-1.5 1.5v1.5M14.5 2.5H16A1.5 1.5 0 0 1 17.5 4v1.5M17.5 14.5V16a1.5 1.5 0 0 1-1.5 1.5h-1.5M5.5 17.5H4A1.5 1.5 0 0 1 2.5 16v-1.5" />
      <circle cx="6.5" cy="10" r="2.25" />
      <circle cx="13.5" cy="10" r="2.25" />
      <path d="M10 6.25v7.5" stroke-width="1.7" />
    </template>

    <!-- In-Place Region Translate (Optical Reticle + Lens Card) -->
    <template v-else-if="name === 'translate-region'">
      <rect x="4.5" y="5" width="11" height="10" rx="2" fill="currentColor" fill-opacity="0.16" stroke="none" />
      <path d="M3 6.5V4.5A1.5 1.5 0 0 1 4.5 3h2M13.5 3h2A1.5 1.5 0 0 1 17 4.5v2M17 13.5v2a1.5 1.5 0 0 1-1.5 1.5h-2M6.5 17h-2A1.5 1.5 0 0 1 3 15.5v-2" />
      <path d="M6.5 8h7M10 6.5V8M7.5 8c.6 2.1 2.2 3.7 4.5 4.4M12.2 8c-.6 2.1-2.2 3.7-4.5 4.4" />
    </template>

    <!-- Screenshot OCR Capture (Optical Viewfinder) -->
    <template v-else-if="name === 'capture'">
      <circle cx="10" cy="10" r="3.5" fill="currentColor" fill-opacity="0.16" stroke="none" />
      <path d="M3 7V5a2 2 0 0 1 2-2h2M13 3h2a2 2 0 0 1 2 2v2M17 13v2a2 2 0 0 1-2 2h-2M7 17H5a2 2 0 0 1-2-2v-2" />
      <circle cx="10" cy="10" r="2.75" />
      <path d="M10 5.5v1M10 13.5v1M5.5 10h1M13.5 10h1" />
    </template>

    <!-- Table Structure Grid -->
    <template v-else-if="name === 'table'">
      <rect x="3" y="3.5" width="14" height="4" rx="1.5" fill="currentColor" fill-opacity="0.18" stroke="none" />
      <rect x="3" y="3.5" width="14" height="13" rx="2" />
      <path d="M3 7.5h14M3 12h14M8.25 7.5v9M13 7.5v9" />
    </template>

    <!-- Hybrid Document -->
    <template v-else-if="name === 'doc'">
      <path d="M5 3.5a1.5 1.5 0 0 1 1.5-1.5H12l3.5 3.5V16.5A1.5 1.5 0 0 1 14 18H6.5A1.5 1.5 0 0 1 5 16.5V3.5Z" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <path d="M5 4a1.5 1.5 0 0 1 1.5-1.5H12l3.5 3.5V16a1.5 1.5 0 0 1-1.5 1.5H6.5A1.5 1.5 0 0 1 5 16V4Z" />
      <path d="M11.75 2.5V6h3.5M7.5 9.5h5M7.5 12.5h5M7.5 15h3" />
    </template>

    <!-- Clipboard Paste -->
    <template v-else-if="name === 'paste'">
      <rect x="5" y="4.5" width="10" height="12.5" rx="1.75" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <path d="M7.5 3.5h5v2.25a.75.75 0 0 1-.75.75h-3.5a.75.75 0 0 1-.75-.75V3.5Z" />
      <path d="M7.5 4.5H6a1.5 1.5 0 0 0-1.5 1.5v10A1.5 1.5 0 0 0 6 17.5h8a1.5 1.5 0 0 0 1.5-1.5V6A1.5 1.5 0 0 0 14 4.5h-1.5" />
      <path d="M7.5 10h5M7.5 13h3.5" />
    </template>

    <!-- Open / Inspect Image -->
    <template v-else-if="name === 'image'">
      <rect x="3" y="4" width="14" height="12" rx="2" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <rect x="3" y="4" width="14" height="12" rx="2" />
      <circle cx="7.5" cy="8" r="1.25" fill="currentColor" stroke="none" />
      <path d="m3.5 14 4-3.75 2.75 2.5 2.5-2.25 3.75 3.5" />
    </template>

    <!-- Zoom In / Inspect Photo -->
    <template v-else-if="name === 'zoom-in'">
      <circle cx="9" cy="9" r="5.25" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <circle cx="9" cy="9" r="5.25" />
      <path d="m13 13 3.75 3.75M9 6.75v4.5M6.75 9h4.5" />
    </template>

    <!-- Zoom Out -->
    <template v-else-if="name === 'zoom-out'">
      <circle cx="9" cy="9" r="5.25" fill="currentColor" fill-opacity="0.14" stroke="none" />
      <circle cx="9" cy="9" r="5.25" />
      <path d="m13 13 3.75 3.75M6.75 9h4.5" />
    </template>

    <!-- Copy Sheets -->
    <template v-else-if="name === 'copy'">
      <rect x="7.5" y="7" width="9" height="10" rx="1.75" fill="currentColor" fill-opacity="0.16" stroke="none" />
      <rect x="7.5" y="7" width="9" height="10" rx="1.75" />
      <path d="M5.5 13H5a1.5 1.5 0 0 1-1.5-1.5v-7A1.5 1.5 0 0 1 5 3h6.5A1.5 1.5 0 0 1 13 4.5V5" />
    </template>

    <!-- Copy Screenshot Image -->
    <template v-else-if="name === 'copy-image'">
      <rect x="7" y="6.5" width="9.5" height="9.5" rx="1.75" fill="currentColor" fill-opacity="0.16" stroke="none" />
      <rect x="7" y="6.5" width="9.5" height="9.5" rx="1.75" />
      <path d="M5 12.5h-.5A1.5 1.5 0 0 1 3 11V4.5A1.5 1.5 0 0 1 4.5 3H11a1.5 1.5 0 0 1 1.5 1.5V5" />
      <path d="m7.5 14 2.5-2.5 2 1.75 1.75-1.5 2.25 2.25" />
    </template>

    <!-- Crop / Cut Selection -->
    <template v-else-if="name === 'crop'">
      <rect x="6" y="6" width="8" height="8" rx="1" fill="currentColor" fill-opacity="0.16" stroke="none" />
      <path d="M6 2.75V14h11.25M14 17.25V6H2.75" />
    </template>

    <!-- Translate Action -->
    <template v-else-if="name === 'translate'">
      <rect x="2.5" y="3.5" width="8.5" height="7" rx="1.75" fill="currentColor" fill-opacity="0.15" stroke="none" />
      <path d="M3.5 5.5h6.5M6.75 4v1.5M4.5 5.5c.45 1.9 1.7 3.3 3.6 4M9 5.5c-.5 1.9-1.7 3.3-3.6 4" />
      <path d="m11 16 2.5-6.25L16 16M12 14h3" />
    </template>

    <!-- Swap Direction -->
    <template v-else-if="name === 'swap'">
      <path d="M4 7h12M13.25 4.25 16 7l-2.75 2.75M16 13H4M6.75 10.25 4 13l2.75 2.75" />
    </template>

    <!-- Refresh / Re-OCR -->
    <template v-else-if="name === 'refresh'">
      <circle cx="10" cy="10" r="6" fill="currentColor" fill-opacity="0.10" stroke="none" />
      <path d="M16 10a6 6 0 1 1-1.7-4.2L16 7.5M16 4v3.5h-3.5" />
    </template>

    <!-- Star Favorite -->
    <template v-else-if="name === 'star'">
      <path
        d="m10 2.75 2.2 4.45 4.9.72-3.55 3.46.84 4.88L10 13.95l-4.39 2.31.84-4.88L2.9 7.92l4.9-.72L10 2.75Z"
        fill="currentColor"
        :fill-opacity="filled ? 0.92 : 0.16"
      />
    </template>

    <!-- History Vault -->
    <template v-else-if="name === 'history'">
      <circle cx="10.25" cy="10" r="6.25" fill="currentColor" fill-opacity="0.12" stroke="none" />
      <path d="M4.2 8.2a6.25 6.25 0 1 1 .8 5.2M3.5 5.25v3.25h3.25M10.25 6.75v3.5l2.5 1.5" />
    </template>

    <!-- Settings Calibration -->
    <template v-else-if="name === 'settings'">
      <circle cx="10" cy="10" r="3" fill="currentColor" fill-opacity="0.18" stroke="none" />
      <path d="M8.6 2.8h2.8l.45 1.85a5.6 5.6 0 0 1 1.4.8l1.82-.55 1.4 2.42-1.37 1.3c.08.45.12.91.12 1.38s-.04.93-.12 1.38l1.37 1.3-1.4 2.42-1.82-.55a5.6 5.6 0 0 1-1.4.8l-.45 1.85H8.6l-.45-1.85a5.6 5.6 0 0 1-1.4-.8l-1.82.55-1.4-2.42 1.37-1.3a6.5 6.5 0 0 1 0-2.76l-1.37-1.3 1.4-2.42 1.82.55a5.6 5.6 0 0 1 1.4-.8l.45-1.85Z" />
      <circle cx="10" cy="10" r="2.4" />
    </template>

    <!-- Light Theme Sun -->
    <template v-else-if="name === 'sun'">
      <circle cx="10" cy="10" r="3.5" fill="currentColor" fill-opacity="0.22" />
      <path d="M10 2.75v1.5M10 15.75v1.5M2.75 10h1.5M15.75 10h1.5M4.87 4.87l1.06 1.06M14.07 14.07l1.06 1.06M15.13 4.87l-1.06 1.06M5.93 14.07l-1.06 1.06" />
    </template>

    <!-- Dark Theme Moon -->
    <template v-else-if="name === 'moon'">
      <path
        d="M15.8 11.9A6.25 6.25 0 0 1 8.1 4.2a6.25 6.25 0 1 0 7.7 7.7Z"
        fill="currentColor"
        fill-opacity="0.22"
      />
    </template>

    <!-- Frosted Glass Planes -->
    <template v-else-if="name === 'glass'">
      <rect x="3.5" y="4" width="9" height="9" rx="2" fill="currentColor" fill-opacity="0.16" />
      <rect x="7.5" y="7" width="9" height="9" rx="2" fill="currentColor" fill-opacity="0.12" />
    </template>

    <!-- Bilingual Split View -->
    <template v-else-if="name === 'bilingual'">
      <rect x="3" y="3.5" width="14" height="5.5" rx="1.5" fill="currentColor" fill-opacity="0.18" />
      <rect x="3" y="11" width="14" height="5.5" rx="1.5" />
      <path d="M5.75 6.25h5M5.75 13.75h8.5" />
    </template>

    <!-- Graphic Backdrop Layer -->
    <template v-else-if="name === 'backdrop'">
      <path d="m10 3.5 7 3.75-7 3.75-7-3.75L10 3.5Z" fill="currentColor" fill-opacity="0.18" />
      <path d="m3 10.5 7 3.75 7-3.75M3 13.5l7 3.75 7-3.75" />
    </template>

    <!-- Peek Original Eye -->
    <template v-else-if="name === 'eye'">
      <path d="M2.5 10s2.8-4.75 7.5-4.75S17.5 10 17.5 10s-2.8 4.75-7.5 4.75S2.5 10 2.5 10Z" fill="currentColor" fill-opacity="0.14" />
      <circle cx="10" cy="10" r="2.25" fill="currentColor" fill-opacity="0.3" />
    </template>

    <!-- Real-Time Watch Radar -->
    <template v-else-if="name === 'watch'">
      <circle cx="10" cy="10" r="6.25" fill="currentColor" fill-opacity="0.12" />
      <path d="M10 10 14 6.5" />
      <circle cx="10" cy="10" r="1.5" fill="currentColor" stroke="none" />
      <path d="M6.8 6.8a4.5 4.5 0 0 0 0 6.4M13.2 13.2a4.5 4.5 0 0 0 1-5" />
    </template>

    <!-- Click-Through Pass Mode -->
    <template v-else-if="name === 'ghost'">
      <rect x="3.5" y="3.5" width="13" height="13" rx="2.5" stroke-dasharray="2.5 2.5" fill="currentColor" fill-opacity="0.12" />
      <path d="m8 7.5 5 2.5-2.25.75-.75 2.25L8 7.5Z" fill="currentColor" fill-opacity="0.35" />
    </template>

    <!-- Pin Always-on-Top -->
    <template v-else-if="name === 'pin'">
      <path d="m12.25 3.5 4.25 4.25-1.5 1.5-1.75-.5-2.75 2.75.5 2.25-1.25 1.25-2.75-2.75L4 15.25l3-3-2.75-2.75 1.25-1.25 2.25.5 2.75-2.75-.5-1.75 2.25-.75Z" fill="currentColor" :fill-opacity="filled ? 0.85 : 0.16" />
    </template>

    <!-- Send to Main Workbench -->
    <template v-else-if="name === 'send-out'">
      <rect x="3.5" y="5.5" width="11" height="11" rx="2" fill="currentColor" fill-opacity="0.12" stroke="none" />
      <path d="M11 4h5v5M16 4l-6.5 6.5M14.5 11.5v3A1.5 1.5 0 0 1 13 16H5.5A1.5 1.5 0 0 1 4 14.5V7A1.5 1.5 0 0 1 5.5 5.5h3" />
    </template>

    <!-- Drag Grip -->
    <template v-else-if="name === 'grip'">
      <circle cx="7.5" cy="5.5" r="1.15" fill="currentColor" stroke="none" />
      <circle cx="12.5" cy="5.5" r="1.15" fill="currentColor" stroke="none" />
      <circle cx="7.5" cy="10" r="1.15" fill="currentColor" stroke="none" />
      <circle cx="12.5" cy="10" r="1.15" fill="currentColor" stroke="none" />
      <circle cx="7.5" cy="14.5" r="1.15" fill="currentColor" stroke="none" />
      <circle cx="12.5" cy="14.5" r="1.15" fill="currentColor" stroke="none" />
    </template>

    <!-- Delete / Trash -->
    <template v-else-if="name === 'trash'">
      <path d="M5.5 6h9l-.7 10a1.5 1.5 0 0 1-1.5 1.4H7.7A1.5 1.5 0 0 1 6.2 16L5.5 6Z" fill="currentColor" fill-opacity="0.14" />
      <path d="M3.5 6h13M8 6V4.25A1.25 1.25 0 0 1 9.25 3h1.5A1.25 1.25 0 0 1 12 4.25V6M8.5 9.25v4.5M11.5 9.25v4.5" />
    </template>

    <!-- Export / Download -->
    <template v-else-if="name === 'download'">
      <path d="M4 13.5v2A1.5 1.5 0 0 0 5.5 17h9a1.5 1.5 0 0 0 1.5-1.5v-2" />
      <path d="M10 3.5v9.25M6.75 9.75 10 13l3.25-3.25" />
    </template>

    <!-- Table Merge Right -->
    <template v-else-if="name === 'merge-right'">
      <rect x="3" y="4" width="14" height="12" rx="1.75" fill="currentColor" fill-opacity="0.12" />
      <path d="M7.5 10h5.5M10.75 7.75 13 10l-2.25 2.25" />
    </template>

    <!-- Table Merge Down -->
    <template v-else-if="name === 'merge-down'">
      <rect x="4" y="3" width="12" height="14" rx="1.75" fill="currentColor" fill-opacity="0.12" />
      <path d="M10 7.5v5.5M7.75 10.75 10 13l2.25-2.25" />
    </template>

    <!-- Table Split -->
    <template v-else-if="name === 'split'">
      <rect x="3" y="4" width="14" height="12" rx="1.75" fill="currentColor" fill-opacity="0.12" />
      <path d="M10 4v12M7.25 10H5.5M14.5 10h-1.75" />
    </template>

    <!-- Plus / Minus -->
    <template v-else-if="name === 'plus'">
      <path d="M10 4.5v11M4.5 10h11" />
    </template>
    <template v-else-if="name === 'minus'">
      <path d="M4.5 10h11" />
    </template>

    <!-- Window Minimize / Close -->
    <template v-else-if="name === 'minimize'">
      <path d="M4.5 10.5h11" />
    </template>
    <template v-else-if="name === 'close'">
      <path d="m5.5 5.5 9 9m0-9-9 9" />
    </template>

    <!-- Status / Utility Glyphs -->
    <template v-else-if="name === 'alert'">
      <path d="M10 3.25 17 15.75H3L10 3.25Z" fill="currentColor" fill-opacity="0.16" />
      <path d="M10 8v3.5M10 13.75h.01" />
    </template>
    <template v-else-if="name === 'bolt'">
      <path d="M11 2.75 4.75 11H10l-1 6.25L15.25 9H10l1-6.25Z" fill="currentColor" fill-opacity="0.24" />
    </template>
    <template v-else-if="name === 'check'">
      <path d="m4.5 10.5 3.5 3.5 7.5-8" />
    </template>
    <template v-else-if="name === 'file-text'">
      <rect x="4" y="3" width="12" height="14" rx="2" fill="currentColor" fill-opacity="0.14" />
      <path d="M7 7.5h6M7 10.5h6M7 13.5h4" />
    </template>
  </svg>
</template>
