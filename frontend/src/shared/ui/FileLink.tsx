import type {ReactNode} from 'react'
import {useApp} from '@/app/store'
import {formatSavedMessage, saveOrDownloadFile} from '@/shared/lib/shareFile'

export function FileLink({href, filename, mime, title, className, children, label}: {
  href: string
  filename: string
  mime: string
  title: string
  className: string
  children: ReactNode
  label?: string
}) {
  const {appInfo, notify} = useApp()
  const canPickSavePath = Boolean(appInfo?.can_pick_save_path)

  return (
    <a className={className} href={href} download aria-label={label}
      onClick={event => {
        if (!canPickSavePath && window.innerWidth > 768) return
        event.preventDefault()
        void saveOrDownloadFile(href, filename, mime, title, canPickSavePath)
          .then(result => {
            if (result.status === 'saved') {
              notify(formatSavedMessage(result, filename), 'success')
            } else if (result.status === 'fallback') {
              window.location.assign(href)
            }
          })
          .catch(err => {
            notify(err instanceof Error ? err.message : '导出文件失败', 'danger')
          })
      }}>
      {children}
    </a>
  )
}
