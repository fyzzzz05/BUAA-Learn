import {useCallback, useEffect, useRef, useState, type FormEvent} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {AlertCircle, BookOpen, Eye, EyeOff, Globe, Lock, RefreshCw, X} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {DirectLoginPrepareResponse, DirectLoginResponse} from '@/app/types'

export function LoginModal({open, onClose}: {open: boolean; onClose: () => void}) {
  const {refresh, loginWithWebView} = useApp()
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [captcha, setCaptcha] = useState('')
  const [showPassword, setShowPassword] = useState(false)
  const [challengeId, setChallengeId] = useState('')
  const [captchaImage, setCaptchaImage] = useState<string | null>(null)
  const [refreshingCaptcha, setRefreshingCaptcha] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState('')
  const [fallbackHighlighted, setFallbackHighlighted] = useState(false)

  const usernameInputRef = useRef<HTMLInputElement>(null)
  const captchaInputRef = useRef<HTMLInputElement>(null)
  const openSeqRef = useRef(0)

  const prepareChallenge = useCallback(async (seq: number) => {
    try {
      const res = await api<DirectLoginPrepareResponse>('/auth/login/prepare', {
        method: 'POST',
      })
      if (openSeqRef.current !== seq) return
      setChallengeId(res.challenge_id || '')
      setCaptchaImage(res.captcha_required ? res.captcha_image || null : null)
      if (res.message) setError(res.message)
    } catch {
      // Allow user to submit cleanly or switch to WebView fallback even if preflight fails.
    }
  }, [])

  useEffect(() => {
    const seq = ++openSeqRef.current
    if (!open) {
      setPassword('')
      setCaptcha('')
      setShowPassword(false)
      setError('')
      setFallbackHighlighted(false)
      return
    }
    setPassword('')
    setCaptcha('')
    setShowPassword(false)
    setError('')
    setFallbackHighlighted(false)
    const timer = window.setTimeout(() => usernameInputRef.current?.focus(), 40)
    void prepareChallenge(seq)
    return () => window.clearTimeout(timer)
  }, [open, prepareChallenge])

  useEffect(() => {
    if (!open) return
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !submitting) {
        onClose()
      }
    }
    window.addEventListener('keydown', onKeyDown)
    return () => window.removeEventListener('keydown', onKeyDown)
  }, [open, submitting, onClose])

  const handleRefreshCaptcha = useCallback(async () => {
    if (refreshingCaptcha || submitting) return
    setRefreshingCaptcha(true)
    setError('')
    try {
      const res = await api<DirectLoginPrepareResponse>('/auth/login/captcha', {
        method: 'POST',
      })
      setChallengeId(res.challenge_id || '')
      setCaptchaImage(res.captcha_image || null)
      setCaptcha('')
      window.setTimeout(() => captchaInputRef.current?.focus(), 20)
    } catch (err) {
      setError(err instanceof Error ? err.message : '无法获取验证码，请重试')
    } finally {
      setRefreshingCaptcha(false)
    }
  }, [refreshingCaptcha, submitting])

  const handleSubmit = useCallback(
    async (e: FormEvent) => {
      e.preventDefault()
      if (submitting) return
      const trimmedUser = username.trim()
      if (!trimmedUser || !password) {
        setError('请输入学号和密码')
        return
      }
      if (captchaImage && !captcha.trim()) {
        setError('请输入图形验证码')
        captchaInputRef.current?.focus()
        return
      }
      setSubmitting(true)
      setError('')
      setFallbackHighlighted(false)
      try {
        const res = await api<DirectLoginResponse>('/auth/login/direct', {
          method: 'POST',
          body: JSON.stringify({
            username: trimmedUser,
            password,
            challenge_id: challengeId || undefined,
            captcha: captcha.trim() || undefined,
          }),
        })
        if (res.status === 'ok') {
          setPassword('')
          setCaptcha('')
          setChallengeId('')
          setCaptchaImage(null)
          await refresh()
          onClose()
          return
        }
        if (res.challenge_id) setChallengeId(res.challenge_id)
        if (res.status === 'captcha_required') {
          setCaptchaImage(res.captcha_image || null)
          setCaptcha('')
          setError(res.error || '请输入图形验证码')
          window.setTimeout(() => captchaInputRef.current?.focus(), 20)
          return
        }
        if (res.status === 'fallback_required') {
          setFallbackHighlighted(true)
          setError(
            res.error || '当前账号需要额外安全验证，请点击下方「微信扫码 / 学校网页登录」',
          )
          return
        }
        if (res.captcha_image !== undefined) {
          setCaptchaImage(res.captcha_image || null)
          setCaptcha('')
        }
        setError(res.error || '学号或密码错误，请重试')
      } catch (err) {
        setError(err instanceof Error ? err.message : '无法连接学校认证服务，请重试')
      } finally {
        setSubmitting(false)
      }
    },
    [username, password, captcha, challengeId, captchaImage, submitting, refresh, onClose],
  )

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
            if (e.target === e.currentTarget && !submitting) onClose()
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
                disabled={submitting}
                onClick={onClose}
              >
                <X size={16} />
              </button>
            </div>

            <form className="wb-login-form" onSubmit={e => void handleSubmit(e)}>
              {error && (
                <div className="wb-alert wb-alert-red wb-login-error" role="alert">
                  <AlertCircle size={15} aria-hidden="true" />
                  <span>{error}</span>
                </div>
              )}

              <div className="wb-login-field">
                <label htmlFor="wb-sso-username">学号 / 统一认证账号</label>
                <input
                  ref={usernameInputRef}
                  id="wb-sso-username"
                  type="text"
                  autoComplete="username"
                  autoCapitalize="off"
                  autoCorrect="off"
                  spellCheck={false}
                  disabled={submitting}
                  placeholder="请输入北航统一认证账号"
                  value={username}
                  onChange={e => setUsername(e.target.value)}
                />
              </div>

              <div className="wb-login-field">
                <label htmlFor="wb-sso-password">密码</label>
                <div className="wb-login-password-wrap">
                  <input
                    id="wb-sso-password"
                    type={showPassword ? 'text' : 'password'}
                    autoComplete="current-password"
                    disabled={submitting}
                    placeholder="请输入统一认证密码"
                    value={password}
                    onChange={e => setPassword(e.target.value)}
                  />
                  <button
                    type="button"
                    className="wb-login-eye-btn"
                    aria-label={showPassword ? '隐藏密码' : '显示密码'}
                    title={showPassword ? '隐藏密码' : '显示密码'}
                    onClick={() => setShowPassword(v => !v)}
                  >
                    {showPassword ? <EyeOff size={15} /> : <Eye size={15} />}
                  </button>
                </div>
              </div>

              {captchaImage && (
                <div className="wb-login-field">
                  <label htmlFor="wb-sso-captcha">图形验证码</label>
                  <div className="wb-login-captcha-row">
                    <input
                      ref={captchaInputRef}
                      id="wb-sso-captcha"
                      type="text"
                      autoComplete="off"
                      disabled={submitting}
                      placeholder="输入右侧字符"
                      value={captcha}
                      onChange={e => setCaptcha(e.target.value)}
                    />
                    <button
                      type="button"
                      className="wb-login-captcha-btn"
                      disabled={refreshingCaptcha || submitting}
                      title="点击刷新验证码"
                      aria-label="刷新图形验证码"
                      onClick={() => void handleRefreshCaptcha()}
                    >
                      <img src={captchaImage} alt="北航统一认证图形验证码" />
                      <span className="wb-login-captcha-refresh" aria-hidden="true">
                        <RefreshCw size={12} className={refreshingCaptcha ? 'wb-spin' : undefined} />
                      </span>
                    </button>
                  </div>
                </div>
              )}

              <button
                type="submit"
                className="wb-btn wb-btn-primary wb-login-submit"
                disabled={submitting}
              >
                {submitting && <RefreshCw size={14} className="wb-spin" aria-hidden="true" />}
                <span>{submitting ? '正在验证并连接教学空间…' : '登录'}</span>
              </button>
            </form>

            <div className="wb-login-divider">
              <span>或</span>
            </div>

            <button
              type="button"
              className={`wb-btn wb-login-fallback ${
                fallbackHighlighted ? 'wb-btn-primary' : 'wb-btn-secondary'
              }`}
              disabled={submitting}
              onClick={() => void loginWithWebView()}
            >
              <Globe size={14} aria-hidden="true" />
              <span>微信扫码 / 学校网页登录</span>
            </button>

            <p className="wb-login-note">
              <Lock size={11} aria-hidden="true" />
              <span>密码仅用于当次向北航统一认证提交，不在本地保存。</span>
            </p>
          </motion.div>
        </motion.div>
      )}
    </AnimatePresence>
  )
}
