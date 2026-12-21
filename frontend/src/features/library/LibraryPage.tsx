import {useEffect, useState} from 'react'
import {Download, FileText, FolderOpen, NotebookPen, Package, Presentation, RefreshCw} from 'lucide-react'
import {libraryApi, type LibraryItem} from '@/app/learningApi'
import {FileLink} from '@/shared/ui/FileLink'
import {EmptyState, PageHeader, SegmentedTabs, SkeletonBlock} from '@/shared/ui/workbench'

const kinds = {
  slides: {label: '课件', icon: Presentation, mime: 'application/pdf'},
  notes: {label: '笔记', icon: NotebookPen, mime: 'text/markdown'},
  transcript: {label: '原文', icon: FileText, mime: 'text/plain'},
  pack: {label: '资料包', icon: Package, mime: 'application/zip'},
}
type Filter = 'all' | keyof typeof kinds
const filters: Filter[] = ['all', 'slides', 'notes', 'transcript', 'pack']

function TextPreview({id}: {id: string}) {
  const [text, setText] = useState('正在读取…')
  useEffect(() => {
    const controller = new AbortController()
    libraryApi.preview(id, controller.signal).then(setText).catch(() => {
      if (!controller.signal.aborted) setText('无法读取本地文件，请刷新列表。')
    })
    return () => controller.abort()
  }, [id])
  return <pre className="wb-library-text">{text}</pre>
}

function FileRow({file}: {file: LibraryItem}) {
  const [open, setOpen] = useState(false)
  const {icon: Icon, label, mime} = kinds[file.kind]
  const href = libraryApi.url(file.id)
  return (
    <li>
      <div className="wb-library-row">
        <Icon size={22} aria-label={label} />
        <div className="min-w-0 flex-1">
          <strong>{file.filename}</strong>
          <div>{file.course}{file.created_at && ' · ' + new Date(file.created_at).toLocaleDateString()}</div>
        </div>
        {!file.available ? <span className="text-[var(--wb-danger)]">文件缺失</span> : (
          <>
            {mime.startsWith('text/') && (
              <button className="wb-btn wb-btn-ghost" aria-expanded={open} onClick={() => setOpen(!open)}>
                {open ? '收起' : '阅读'}
              </button>
            )}
            <FileLink className="wb-btn wb-btn-secondary" href={href} filename={file.filename}
              title={file.course} mime={mime} label={'下载 ' + file.filename}>
              <Download size={16} />
            </FileLink>
          </>
        )}
      </div>
      {open && file.available && <TextPreview id={file.id} />}
    </li>
  )
}

export function LibraryPage() {
  const [files, setFiles] = useState<LibraryItem[] | null>(null)
  const [revision, setRevision] = useState(0)
  const [failed, setFailed] = useState(false)
  const [filter, setFilter] = useState<Filter>('all')
  const [query, setQuery] = useState('')
  useEffect(() => {
    const controller = new AbortController()
    setFailed(false)
    libraryApi.list(controller.signal).then(({files}) => {
      if (!controller.signal.aborted) setFiles(files)
    }).catch(() => {
      if (!controller.signal.aborted) setFailed(true)
    })
    return () => controller.abort()
  }, [revision])
  const term = query.trim().toLowerCase()
  const matches = files?.filter(file => [file.course, file.filename].some(s => s.toLowerCase().includes(term)))
  const visible = matches?.filter(file => filter === 'all' || file.kind === filter)
  const icon = <FolderOpen size={26} />
  return (
    <div className="wb-page">
      <PageHeader title="学习空间" actions={
        <button className="wb-btn wb-btn-secondary" onClick={() => setRevision(n => n + 1)}>
          <RefreshCw size={14} />刷新
        </button>
      } />
      {failed ? <EmptyState icon={icon} title="无法读取本地文件列表" /> :
        !files ? <SkeletonBlock /> :
        !files.length ? <EmptyState icon={icon} title="还没有导出的文件" /> : (
          <>
            <div className="wb-library-tools">
              <SegmentedTabs<Filter> id="file-kind" value={filter} onChange={setFilter} ariaLabel="文件类型"
                options={filters.map(value => ({
                  value, label: value === 'all' ? '全部' : kinds[value].label,
                  count: matches?.filter(file => value === 'all' || file.kind === value).length,
                }))} />
              <input type="search" className="wb-input" value={query} placeholder="搜索课程或文件名"
                aria-label="搜索课程或文件名" onChange={event => setQuery(event.target.value)} />
            </div>
            {visible?.length ? <ul className="wb-library-list">
              {visible.map(file => <FileRow key={file.id} file={file} />)}
            </ul> : <EmptyState icon={icon} title="没有匹配的文件" />}
          </>
        )}
    </div>
  )
}
