import {useEffect, useState} from 'react'
import {ArrowUpRight, ChevronRight, Clock3, RefreshCw, Terminal} from 'lucide-react'
import {api} from '@/app/api'
import {courseHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {DiagnosticRun, JobItem} from '@/app/types'
import {formatDateTime} from '@/shared/lib/format'
import {
  EmptyState,
  PageHeader,
  SegmentedTabs,
  SkeletonBlock,
  StatusBadge,
} from '@/shared/ui/workbench'

const JOB_LABELS: Record<string, string> = {
  sync: '同步课程',
  recordings: '同步最新回放',
  schedule: '同步近期日程',
  timetable: '同步学期课表',
  'timetable-sync': '同步学期课表',
  'batch-fetch': '批量获取课堂材料',
  'course-sync': '同步课次目录',
  materials: '获取课堂材料',
  analyze: '生成时间轴笔记',
  'slides-pdf': '导出去重 PDF',
  automation: '课程自动化',
  'replay-index': '建立问答索引',
}

function jobStatusBadge(status: JobItem['status']) {
  if (status === 'completed') return <StatusBadge tone="green">已完成</StatusBadge>
  if (status === 'failed' || status === 'interrupted') return <StatusBadge tone="danger">未完成</StatusBadge>
  if (status === 'running') return <StatusBadge tone="blue">进行中</StatusBadge>
  return <StatusBadge tone="amber">排队中</StatusBadge>
}

export function JobsPage({
  initialTab = 'tasks',
  onNavigate,
}: {
  initialTab?: string
  onNavigate: (href: string) => void
}) {
  const {state, loading, refresh} = useApp()
  const [tab, setTab] = useState<'tasks' | 'assistant'>(
    initialTab === 'assistant' ? 'assistant' : 'tasks',
  )
  const [diagnostics, setDiagnostics] = useState<DiagnosticRun[]>([])
  const [revision, setRevision] = useState(0)
  const [diagError, setDiagError] = useState('')
  const [loadingDiag, setLoadingDiag] = useState(false)

  useEffect(() => {
    setTab(initialTab === 'assistant' ? 'assistant' : 'tasks')
  }, [initialTab])

  useEffect(() => {
    setDiagnostics([])
    setDiagError('')
    if (tab !== 'assistant' || !state?.auth.profile?.owner) return
    const controller = new AbortController()
    const {signal} = controller
    setLoadingDiag(true)
    void api<{runs: DiagnosticRun[]}>('/assistant/diagnostics', {signal})
      .then(res => { if (!signal.aborted) setDiagnostics(res.runs) })
      .catch(err => { if (!signal.aborted) setDiagError(err instanceof Error ? err.message : '无法读取问答记录') })
      .finally(() => { if (!signal.aborted) setLoadingDiag(false) })
    return () => controller.abort()
  }, [tab, state?.auth.profile?.owner, revision])

  const jobs = state?.jobs ?? []
  const courseNames = Object.fromEntries(
    (state?.courses ?? []).map(c => [c.id, c.name]),
  )

  return (
    <div className="wb-page">
      <PageHeader
        title="任务状态"
        actions={
          <button
            type="button"
            className="wb-btn wb-btn-secondary"
            onClick={() => tab === 'assistant' ? setRevision(n => n + 1) : void refresh()}
          >
            <RefreshCw size={14} aria-hidden="true" />
            <span>刷新</span>
          </button>
        }
      />

      <div className="mb-5">
        <SegmentedTabs<'tasks' | 'assistant'>
          id="jobs-tabs"
          value={tab}
          onChange={next => {
            setTab(next)
            onNavigate(next === 'assistant' ? '#/jobs/assistant' : '#/jobs')
          }}
          ariaLabel="任务状态视图"
          options={[
            {value: 'tasks', label: '后台任务', count: jobs.length},
            {value: 'assistant', label: '问答诊断'},
          ]}
        />
      </div>

      {tab === 'tasks' ? (
        loading && !state ? (
          <div className="wb-skeleton-stack">
            <SkeletonBlock className="h-16 w-full" />
            <SkeletonBlock className="h-16 w-full" />
          </div>
        ) : jobs.length === 0 ? (
          <EmptyState compact icon={<Clock3 size={24} />} title="暂无后台任务记录" />
        ) : (
          <div className="wb-surface-list">
            {jobs.map(job => {
              const kindLabel = JOB_LABELS[job.kind] || job.kind
              const targetLabel =
                job.target_label || (job.target ? courseNames[job.target] : undefined)
              const courseId =
                job.course_id ||
                (job.target && courseNames[job.target] ? job.target : undefined)
              const lessonId =
                job.kind === 'materials' && job.target && courseId ? job.target : undefined
              const jumpHref = courseId ? courseHref(courseId, lessonId) : undefined
              const metaParts = [
                targetLabel ? kindLabel : '',
                job.updated_at ? formatDateTime(job.updated_at) : '',
              ].filter(Boolean)

              return (
                <div key={job.id} className="wb-job-row">
                  <div className="wb-job-name">
                    <strong>{targetLabel || kindLabel}</strong>
                    {metaParts.length > 0 && <span>{metaParts.join(' · ')}</span>}
                  </div>
                  <div className="wb-job-msg">
                    <p>{job.message || '等待执行…'}</p>
                    {job.status === 'running' && typeof job.progress === 'number' && (
                      <div className="wb-progress-bar">
                        <span style={{width: `${Math.min(100, Math.max(4, Math.round(job.progress * 100)))}%`}} />
                      </div>
                    )}
                  </div>
                  <div className="wb-setting-inline">
                    {jobStatusBadge(job.status)}
                    {jumpHref && (
                      <button
                        type="button"
                        className="wb-setting-ghost-btn"
                        aria-label={`查看 ${targetLabel || kindLabel}`}
                        onClick={() => onNavigate(jumpHref)}
                      >
                        <ArrowUpRight size={14} aria-hidden="true" />
                      </button>
                    )}
                  </div>
                </div>
              )
            })}
          </div>
        )
      ) : loadingDiag ? (
        <div className="wb-skeleton-stack">
          <SkeletonBlock className="h-16 w-full" />
          <SkeletonBlock className="h-16 w-full" />
        </div>
      ) : diagError ? (
        <p role="alert" className="wb-auto-error">{diagError}</p>
      ) : diagnostics.length === 0 ? (
        <EmptyState compact icon={<Terminal size={24} />} title="暂无课程问答诊断记录" />
      ) : (
        <div className="wb-surface-list">
          {diagnostics.map(run => (
            <details key={run.id} className="wb-diag-row">
              <summary>
                <ChevronRight size={14} className="wb-tl-chevron" aria-hidden="true" />
                <span className="wb-diag-q">{run.question || run.id}</span>
                <span className="wb-mono-meta">
                  {run.duration_ms ? `${(run.duration_ms / 1000).toFixed(1)}s` : ''}
                </span>
                <StatusBadge
                  tone={
                    run.status === 'completed'
                      ? 'green'
                      : run.status === 'failed'
                        ? 'danger'
                        : 'neutral'
                  }
                >
                  {run.status || 'unknown'}
                </StatusBadge>
              </summary>
              <div className="wb-diag-body">
                {run.model && <p>模型：{run.model}</p>}
                {run.requests !== undefined && <p>调用轮次：{run.requests}</p>}
                {run.prompt_chars !== undefined && (
                  <p>发送课堂文字量：{run.prompt_chars.toLocaleString('zh-CN')} 字符</p>
                )}
                {run.error && <p className="wb-auto-error">错误：{run.error}</p>}
              </div>
            </details>
          ))}
        </div>
      )}
    </div>
  )
}
