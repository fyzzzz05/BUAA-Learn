import {useCallback, useEffect, useRef, useState, type FormEvent} from 'react'
import {AlertCircle, Eye, EyeOff, RefreshCw} from 'lucide-react'
import {Checkbox} from '@/shared/ui/checkbox'
import {api, ApiError} from '@/app/api'
import {useApp} from '@/app/store'
import type {DirectLoginPrepareResponse, DirectLoginResponse} from '@/app/types'

let attemptedAutoLogin = false

export function LoginForm({
  active,
  initialNotice,
  onSuccess,
  onBusyChange,
}: {
  active: boolean
  initialNotice?: string
  onSuccess?: () => void
  onBusyChange?: (busy: boolean) => void
}) {
  const {refresh, loginWithWebView, notify} = useApp()
  const [username, setUsername] = useState('')
  const [password, setPassword] = useState('')
  const [canRemember, setCanRemember] = useState(false)
  const [remember, setRemember] = useState(false)
  const [autoLogin, setAutoLogin] = useState(false)
  const [savedUser, setSavedUser] = useState('')
  const [useSaved, setUseSaved] = useState(false)
  const [loadingOptions, setLoadingOptions] = useState(true)
  const [autoPending, setAutoPending] = useState(false)
  const formRef = useRef<HTMLFormElement>(null)
  const [captcha, setCaptcha] = useState('')
  const [showPassword, setShowPassword] = useState(false)
  const [challengeId, setChallengeId] = useState('')
  const [captchaImage, setCaptchaImage] = useState<string | null>(null)
  const [refreshingCaptcha, setRefreshingCaptcha] = useState(false)
  const [submitting, setSubmitting] = useState(false)
  const [error, setError] = useState('')
  const [fallbackRequired, setFallbackRequired] = useState(false)

  const usernameInputRef = useRef<HTMLInputElement>(null)
  const captchaInputRef = useRef<HTMLInputElement>(null)
  const activeSeqRef = useRef(0)

  const prepareChallenge = useCallback(async (seq: number) => {
    try {
      const res = await api<DirectLoginPrepareResponse>('/auth/login/prepare', {
        method: 'POST',
      })
      if (activeSeqRef.current !== seq) return
      setChallengeId(res.challenge_id || '')
      setCaptchaImage(res.captcha_required ? res.captcha_image || null : null)
      if (res.message) setError(res.message)
    } catch {
      // Allow user to submit cleanly or switch to WebView fallback even if preflight fails.
    }
  }, [])

  useEffect(() => {
    const seq = ++activeSeqRef.current
    setPassword('')
    setCaptcha('')
    setShowPassword(false)
    setError('')
    setFallbackRequired(false)
    if (!active) return
    setLoadingOptions(true)
    setChallengeId('')
    setCaptchaImage(null)
    setAutoPending(false)
    setCanRemember(false)
    setSavedUser('')
    setUseSaved(false)
    setRemember(false)
    setAutoLogin(false)
    void api<{username: string | null; auto_login: boolean; can_remember_password: boolean}>(
      '/auth/login/options', {method: 'POST'},
    )
      .then(options => {
        if (seq !== activeSeqRef.current) return
        const supported = options.can_remember_password === true
        const user = supported ? options.username || '' : ''
        setCanRemember(supported)
        setUsername(user)
        setSavedUser(user)
        setRemember(!!user)
        setUseSaved(!!user)
        setAutoLogin((!supported || !!user) && options.auto_login)
        setAutoPending(!!user && options.auto_login && !onSuccess && !attemptedAutoLogin)
      })
      .catch(() => {
        if (seq === activeSeqRef.current) setError('无法读取登录设置，请手动登录')
      })
      .finally(() => {
        if (seq === activeSeqRef.current) setLoadingOptions(false)
      })
    void prepareChallenge(seq)
    return () => { activeSeqRef.current++ }
  }, [active, prepareChallenge])

  useEffect(() => {
    onBusyChange?.(submitting)
  }, [submitting, onBusyChange])

  useEffect(() => {
    if (!autoPending || !challengeId || loadingOptions) return
    setAutoPending(false)
    if (captchaImage) {
      captchaInputRef.current?.focus()
    } else if (!attemptedAutoLogin && useSaved && autoLogin) {
      attemptedAutoLogin = true
      formRef.current?.requestSubmit()
    }
  }, [autoPending, challengeId, loadingOptions, captchaImage, useSaved, autoLogin])

  const changeRemember = async (checked: boolean) => {
    setAutoPending(false)
    if (!checked && savedUser && savedUser === username.trim()) {
      setLoadingOptions(true)
      try {
        await api('/auth/login/forget', {method: 'POST'})
        setSavedUser('')
        setUseSaved(false)
      } catch (err) {
        setError(err instanceof Error ? err.message : '无法删除保存的密码')
        return
      } finally {
        setLoadingOptions(false)
      }
    }
    setRemember(checked)
    if (!checked) setAutoLogin(false)
  }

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
      if (submitting || loadingOptions || refreshingCaptcha) return
      setAutoPending(false)
      const trimmedUser = username.trim()
      if (!trimmedUser || (!password && !useSaved)) {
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
      setFallbackRequired(false)
      try {
        const res = await api<DirectLoginResponse>('/auth/login/direct', {
          method: 'POST',
          body: JSON.stringify({
            username: trimmedUser,
            password: useSaved ? undefined : password,
            ...(canRemember && {use_saved: useSaved, remember_password: remember}),
            auto_login: autoLogin,
            challenge_id: challengeId || undefined,
            captcha: captcha.trim() || undefined,
          }),
        })
        if (res.status === 'ok') {
          setPassword('')
          setCaptcha('')
          setChallengeId('')
          setCaptchaImage(null)
          if (res.warning) notify(res.warning, 'danger')
          await refresh()
          onSuccess?.()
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
          setFallbackRequired(true)
          setError(
            res.error || '当前账号需要额外安全验证，请使用学校网页验证完成登录',
          )
          return
        }
        if (res.captcha_image !== undefined) {
          setCaptchaImage(res.captcha_image || null)
          setCaptcha('')
        }
        setError(res.error || '学号或密码错误，请重试')
      } catch (err) {
        if (useSaved && err instanceof ApiError && err.status === 400) {
          setUseSaved(false)
          setAutoLogin(false)
        }
        setError(err instanceof Error ? err.message : '无法连接学校认证服务，请重试')
      } finally {
        setSubmitting(false)
      }
    },
    [canRemember, remember, autoLogin, useSaved, loadingOptions, refreshingCaptcha, notify, username, password, captcha, challengeId, captchaImage, submitting, refresh, onSuccess],
  )

  return (
    <div className="wb-login-form-wrap">
      <form ref={formRef} className="wb-login-form" onSubmit={e => void handleSubmit(e)}>
        {error ? (
          <div className="wb-alert wb-alert-red wb-login-error" role="alert">
            <AlertCircle size={15} aria-hidden="true" />
            <span>{error}</span>
            {fallbackRequired && (
              <button
                type="button"
                className="wb-btn wb-btn-secondary wb-login-error-action"
                disabled={submitting || loadingOptions}
                onClick={() => void loginWithWebView()}
              >
                使用学校网页验证
              </button>
            )}
          </div>
        ) : initialNotice ? (
          <div className="wb-alert wb-alert-amber wb-login-error" role="status">
            <AlertCircle size={15} aria-hidden="true" />
            <span>{initialNotice}</span>
          </div>
        ) : null}

        <div className="wb-login-field">
          <label htmlFor="wb-sso-username">学号 / 统一认证账号</label>
          <input
            ref={usernameInputRef}
            id="wb-sso-username"
            type="text"
            autoComplete={canRemember ? 'username' : 'off'}
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            disabled={submitting || loadingOptions}
            placeholder="请输入北航统一认证账号"
            value={username}
            onChange={e => {
              setUsername(e.target.value)
              setPassword('')
              setUseSaved(false)
              setAutoPending(false)
              if (canRemember) setAutoLogin(false)
              setRemember(false)
            }}
          />
        </div>

        <div className="wb-login-field">
          <label htmlFor="wb-sso-password">密码</label>
          <div className="wb-login-password-wrap">
            <input
              id="wb-sso-password"
              type={showPassword ? 'text' : 'password'}
              autoComplete={canRemember ? 'current-password' : 'off'}
              disabled={submitting || loadingOptions}
              placeholder={useSaved ? '••••••••' : '请输入统一认证密码'}
              onKeyDown={e => {
                if (useSaved && (e.key === 'Backspace' || e.key === 'Delete')) {
                  setUseSaved(false)
                  setAutoPending(false)
                }
              }}
              value={password}
              onChange={e => { setUseSaved(false); setPassword(e.target.value) }}
            />
            <button
              type="button"
              className="wb-login-eye-btn"
              hidden={useSaved}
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
                disabled={submitting || loadingOptions}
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

        <div className="wb-login-options">
          {canRemember && (
            <label>
              <Checkbox checked={remember} disabled={submitting || loadingOptions}
                onCheckedChange={checked => void changeRemember(checked)} />
              记住密码
            </label>
          )}
          <label>
            <Checkbox checked={autoLogin} disabled={submitting || loadingOptions}
              onCheckedChange={checked => {
                setAutoPending(false)
                setAutoLogin(checked)
                if (checked && canRemember) setRemember(true)
              }} />
            {canRemember ? '自动登录' : '保持登录'}
          </label>
        </div>

        <button
          type="submit"
          className="wb-btn wb-btn-primary wb-login-submit"
          disabled={submitting || loadingOptions}
        >
          {submitting && <RefreshCw size={14} className="wb-spin" aria-hidden="true" />}
          <span>{submitting ? '正在验证并连接教学空间…' : '登录'}</span>
        </button>
      </form>
    </div>
  )
}
