import {StrictMode} from 'react'
import {createRoot} from 'react-dom/client'
import {MotionConfig} from 'motion/react'
import {App} from './App'

const container = document.getElementById('root')
if (container) {
  createRoot(container).render(
    <StrictMode>
      <MotionConfig reducedMotion="user">
        <App />
      </MotionConfig>
    </StrictMode>,
  )
}
