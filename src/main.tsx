import { StrictMode } from 'react'
import { createRoot } from 'react-dom/client'
import './index.css'
import App from './App.tsx'

import { detectLanguage, setLanguage } from './i18n'
import { useAccountStore } from './stores/useAccountStore'

void detectLanguage().then(() => {
  setLanguage(useAccountStore.getState().config.language)
  useAccountStore.subscribe((state, previous) => {
    if (state.config.language !== previous.config.language) setLanguage(state.config.language)
  })

  createRoot(document.getElementById('root')!).render(
    <StrictMode>
      <App />
    </StrictMode>,
  )
})
