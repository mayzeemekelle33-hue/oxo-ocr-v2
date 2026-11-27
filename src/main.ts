import { createApp } from 'vue'
import './styles/app.css'
import MainWindow from './windows/MainWindow.vue'
import SelectorWindow from './windows/SelectorWindow.vue'
import RegionOverlayWindow from './windows/RegionOverlayWindow.vue'

const hash = window.location.hash || '#main'

if (hash.startsWith('#selector')) {
  createApp(SelectorWindow).mount('#app')
} else if (hash.startsWith('#overlay')) {
  document.documentElement.classList.add('win-transparent')
  createApp(RegionOverlayWindow).mount('#app')
} else {
  createApp(MainWindow).mount('#app')
}
