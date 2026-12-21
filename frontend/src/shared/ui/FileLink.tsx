import type {ReactNode} from 'react'
import {shareOrDownloadUrl} from '@/shared/lib/shareFile'

export function FileLink({href, filename, mime, title, className, children, label}: {
  href: string
  filename: string
  mime: string
  title: string
  className: string
  children: ReactNode
  label?: string
}) {
  return (
    <a className={className} href={href} download aria-label={label}
      onClick={event => {
        if (window.innerWidth > 768) return
        event.preventDefault()
        void shareOrDownloadUrl(href, filename, mime, title).then(result => {
          if (result === 'fallback') window.location.assign(href)
        })
      }}>
      {children}
    </a>
  )
}
