import {Dialog} from '@base-ui/react/dialog'
import {X} from 'lucide-react'
import {formatClock} from '@/shared/lib/format'

export function SlidePreview({slide, onClose}: {
  slide: {url: string; title: string; time?: number} | null
  onClose: () => void
}) {
  if (!slide) return null
  const title = slide.time === undefined ? slide.title : `${slide.title} · ${formatClock(slide.time)}`
  return (
    <Dialog.Root open onOpenChange={open => { if (!open) onClose() }}>
      <Dialog.Portal>
        <Dialog.Backdrop className="wb-cmd-backdrop" />
        <Dialog.Popup className="wb-slide-lightbox">
          <div className="wb-slide-lightbox-bar">
            <Dialog.Title render={<span />}>{title}</Dialog.Title>
            <Dialog.Close className="wb-icon-btn" aria-label="关闭大图">
              <X size={16} />
            </Dialog.Close>
          </div>
          <img src={slide.url} alt={title} />
        </Dialog.Popup>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
