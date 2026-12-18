import {useEffect, useState} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {BookOpen, X} from 'lucide-react'
import {LoginForm} from './LoginForm'

export function LoginModal({open, onClose}: {open: boolean; onClose: () => void}) {
  const [busy, setBusy] = useState(false)

  useEffect(() => {
    if (!open) {
      setBusy(false)
      return
    }
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !busy) {
        onClose()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, busy, onClose])

  return (
    <AnimatePresence>
      {open && (
        <motion.div
          className="wb-login-backdrop"
          initial={{opacity: 0}}
          animate={{opacity: 1}}
          exit={{opacity: 0}}
          transition={{duration: 0.14}}
          onMouseDown={e => {
            if (e.target === e.currentTarget && !busy) onClose()
          }}
        >
          <motion.div
            role="dialog"
            aria-modal="true"
            aria-labelledby="wb-login-heading"
            className="wb-login-dialog"
            initial={{opacity: 0, scale: 0.98, y: 6}}
            animate={{opacity: 1, scale: 1, y: 0}}
            exit={{opacity: 0, scale: 0.98, y: 4}}
            transition={{duration: 0.16, ease: [0.22, 1, 0.36, 1]}}
          >
            <div className="wb-login-head">
              <div className="wb-login-title-wrap">
                <span className="wb-login-mark" aria-hidden="true">
                  <BookOpen size={16} />
                </span>
                <h2 id="wb-login-heading">登录北航账号</h2>
              </div>
              <button
                type="button"
                className="wb-icon-btn"
                aria-label="关闭登录窗口"
                disabled={busy}
                onClick={onClose}
              >
                <X size={16} />
              </button>
            </div>

            <LoginForm active={open} onSuccess={onClose} onBusyChange={setBusy} />
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}
