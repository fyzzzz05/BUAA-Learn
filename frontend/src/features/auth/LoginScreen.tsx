import {BookOpen} from 'lucide-react'
import {useApp} from '@/app/store'
import {ToastViewport} from '@/shared/ui/workbench'
import {LoginForm} from './LoginForm'

export function LoginScreen() {
  const {state, toasts, dismissToast, enterOfflineMode} = useApp()
  const expiredNotice =
    state?.auth.state === 'error' && state.auth.message.includes('过期')
      ? '北航登录已过期，请重新登录以同步最新课程'
      : undefined

  return (
    <main className="wb-login-screen">
      <div className="wb-login-shell">
        <header className="wb-login-brand">
          <span className="wb-login-brand-emblem" aria-hidden="true">
            <BookOpen size={22} />
          </span>
          <h1 className="wb-login-brand-name">
            BUAA <em>Learn</em>
          </h1>
        </header>

        <section className="wb-login-card" aria-label="登录北航账号">
          <LoginForm active initialNotice={expiredNotice} />
          {expiredNotice && state?.auth.profile.owner && (
            <button type="button" className="wb-btn wb-btn-ghost w-full mt-3" onClick={() => {
              window.location.hash = '#/library'
              enterOfflineMode()
            }}>
              打开本地学习空间
            </button>
          )}
        </section>
      </div>

      <ToastViewport toasts={toasts} onDismiss={dismissToast} />
    </main>
  )
}
