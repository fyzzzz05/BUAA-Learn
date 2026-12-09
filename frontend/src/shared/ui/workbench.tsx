import {useEffect, type ReactNode} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {AlertCircle, CheckCircle2, X} from 'lucide-react'
import type {ToastMessage} from '@/app/store'
import {cn} from '@/shared/lib/utils'

export function PageHeader({
  title,
  meta,
  actions,
  backLink,
}: {
  title: string
  meta?: ReactNode
  actions?: ReactNode
  backLink?: ReactNode
}) {
  return (
    <header className="wb-page-header">
      <div className="wb-page-header-left">
        {backLink && <div className="wb-page-back">{backLink}</div>}
        <div className="wb-page-title-row">
          <h1>{title}</h1>
          {meta && <div className="wb-page-meta">{meta}</div>}
        </div>
      </div>
      {actions && <div className="wb-page-actions">{actions}</div>}
    </header>
  )
}

export function StatusBadge({
  tone = 'neutral',
  children,
  className,
}: {
  tone?: 'neutral' | 'blue' | 'green' | 'amber' | 'danger'
  children: ReactNode
  className?: string
}) {
  return <span className={cn('wb-badge', `wb-badge-${tone}`, className)}>{children}</span>
}

export function EmptyState({
  icon,
  title,
  description,
  action,
  compact = false,
}: {
  icon: ReactNode
  title: string
  description?: string
  action?: ReactNode
  compact?: boolean
}) {
  return (
    <div className={cn('wb-empty', compact && 'wb-empty-compact')}>
      <div className="wb-empty-icon" aria-hidden="true">
        {icon}
      </div>
      <h2>{title}</h2>
      {description && <p>{description}</p>}
      {action && <div className="wb-empty-action">{action}</div>}
    </div>
  )
}

export function SegmentedTabs<T extends string>({
  id,
  value,
  onChange,
  options,
  ariaLabel,
}: {
  id: string
  value: T
  onChange: (next: T) => void
  options: {value: T; label: string; count?: number | string}[]
  ariaLabel: string
}) {
  return (
    <div className="wb-segmented" role="tablist" aria-label={ariaLabel}>
      {options.map(opt => {
        const active = opt.value === value
        return (
          <button
            key={opt.value}
            type="button"
            role="tab"
            aria-selected={active}
            className={cn('wb-segmented-btn', active && 'is-active')}
            onClick={() => onChange(opt.value)}
          >
            {active && (
              <motion.span
                layoutId={`seg-pill-${id}`}
                className="wb-segmented-pill"
                transition={{type: 'spring', stiffness: 460, damping: 36}}
              />
            )}
            <span className="wb-segmented-label">
              {opt.label}
              {opt.count !== undefined && <span className="wb-segmented-count">{opt.count}</span>}
            </span>
          </button>
        )
      })}
    </div>
  )
}

export function SlideOverDrawer({
  open,
  onClose,
  title,
  subtitle,
  badge,
  children,
  footer,
}: {
  open: boolean
  onClose: () => void
  title: string
  subtitle?: string
  badge?: ReactNode
  children: ReactNode
  footer?: ReactNode
}) {
  useEffect(() => {
    if (!open) return
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') onClose()
    }
    window.addEventListener('keydown', onKey)
    return () => window.removeEventListener('keydown', onKey)
  }, [open, onClose])

  return (
    <AnimatePresence>
      {open && (
        <>
          <motion.div
            className="wb-drawer-backdrop"
            initial={{opacity: 0}}
            animate={{opacity: 1}}
            exit={{opacity: 0}}
            transition={{duration: 0.16}}
            onClick={onClose}
            aria-hidden="true"
          />
          <motion.aside
            role="dialog"
            aria-modal="true"
            aria-label={title}
            className="wb-drawer"
            initial={{x: 28, opacity: 0}}
            animate={{x: 0, opacity: 1}}
            exit={{x: 24, opacity: 0}}
            transition={{duration: 0.2, ease: [0.16, 1, 0.3, 1]}}
          >
            <div className="wb-drawer-head">
              <div className="wb-drawer-title-wrap">
                {badge && <div className="wb-drawer-badge">{badge}</div>}
                <h3>{title}</h3>
                {subtitle && <p>{subtitle}</p>}
              </div>
              <button
                type="button"
                className="wb-icon-btn"
                onClick={onClose}
                aria-label="关闭面板"
              >
                <X size={17} />
              </button>
            </div>
            <div className="wb-drawer-body">{children}</div>
            {footer && <div className="wb-drawer-footer">{footer}</div>}
          </motion.aside>
        </>
      )}
    </AnimatePresence>
  )
}

export function SkeletonBlock({className}: {className?: string}) {
  return <div className={cn('wb-skeleton', className)} aria-hidden="true" />
}

export function ToastViewport({
  toasts,
  onDismiss,
}: {
  toasts: ToastMessage[]
  onDismiss: (id: number) => void
}) {
  return (
    <div className="wb-toast-viewport" role="status" aria-live="polite">
      <AnimatePresence initial={false}>
        {toasts.map(item => (
          <motion.div
            key={item.id}
            layout
            initial={{opacity: 0, y: 12, scale: 0.96}}
            animate={{opacity: 1, y: 0, scale: 1}}
            exit={{opacity: 0, y: 8, scale: 0.96}}
            transition={{duration: 0.18, ease: [0.16, 1, 0.3, 1]}}
            className={cn('wb-toast', `wb-toast-${item.tone}`)}
          >
            {item.tone === 'success' && <CheckCircle2 size={15} aria-hidden="true" />}
            {item.tone === 'danger' && <AlertCircle size={15} aria-hidden="true" />}
            <span>{item.text}</span>
            <button
              type="button"
              className="wb-toast-close"
              onClick={() => onDismiss(item.id)}
              aria-label="关闭提示"
            >
              <X size={13} />
            </button>
          </motion.div>
        ))}
      </AnimatePresence>
    </div>
  )
}
