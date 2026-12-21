import {useMemo, useState} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {AlertTriangle, RefreshCw, Search, Timer} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {AutomationRule} from '@/app/types'
import {Checkbox} from '@/shared/ui/checkbox'
import {Switch} from '@/shared/ui/switch'
import {formatDateTime} from '@/shared/lib/format'
import {EmptyState, PageHeader, SkeletonBlock, StatusBadge} from '@/shared/ui/workbench'

interface Choice {
  enabled: boolean
  auto_analyze: boolean
}

const OFF: Choice = {enabled: false, auto_analyze: false}
const normalize = (c: Choice): Choice => ({enabled: c.enabled, auto_analyze: c.enabled && c.auto_analyze})
const sameChoice = (a: Choice, b: Choice) => a.enabled === b.enabled && a.auto_analyze === b.auto_analyze

export function AutomationsPage() {
  const {state, loading, refresh, enqueueAction, notify} = useApp()
  const [changes, setChanges] = useState<Record<string, Choice>>({})
  const [query, setQuery] = useState('')
  const [enabledOnly, setEnabledOnly] = useState(false)
  const [saving, setSaving] = useState(false)
  const [backfilling, setBackfilling] = useState(false)
  const [runningDue, setRunningDue] = useState(false)
  const [errors, setErrors] = useState<Record<string, string>>({})

  const courses = state?.courses ?? []
  const rules = state?.automations ?? []

  const ruleMap = useMemo(() => {
    const map = new Map<string, AutomationRule>()
    for (const r of rules) map.set(r.course_id, r)
    return map
  }, [rules])

  const baseline = (id: string): Choice => {
    const r = ruleMap.get(id)
    return r ? normalize({enabled: r.enabled, auto_analyze: r.auto_analyze}) : OFF
  }

  const selected = (id: string): Choice => normalize(changes[id] ?? baseline(id))

  const orderedCourses = useMemo(() => {
    return [...courses].sort(
      (a, b) =>
        Number(ruleMap.get(b.id)?.enabled || false) - Number(ruleMap.get(a.id)?.enabled || false) ||
        (b.recording_count || 0) - (a.recording_count || 0) ||
        a.name.localeCompare(b.name, 'zh-CN'),
    )
  }, [courses, ruleMap])

  const filtered = useMemo(() => {
    const q = query.trim().toLocaleLowerCase()
    return orderedCourses.filter(c => {
      if (enabledOnly && !selected(c.id).enabled) return false
      if (!q) return true
      return `${c.name} ${c.teachers ?? ''} ${c.code ?? ''}`.toLocaleLowerCase().includes(q)
    })
  }, [orderedCourses, query, enabledOnly, changes, ruleMap])

  const dirtyIds = Object.keys(changes)
  const enabledCount = courses.filter(c => selected(c.id).enabled).length

  function patchCourses(ids: string[], patch: Partial<Choice>) {
    setChanges(prev => {
      const next = {...prev}
      for (const id of ids) {
        const cur = normalize(prev[id] ?? baseline(id))
        const updated = normalize({...cur, ...patch})
        if (sameChoice(updated, baseline(id))) {
          delete next[id]
        } else {
          next[id] = updated
        }
      }
      return next
    })
    setErrors(prev => {
      const next = {...prev}
      for (const id of ids) delete next[id]
      return next
    })
  }

  async function saveChanges() {
    if (dirtyIds.length === 0) return
    setSaving(true)
    const nextErrors: Record<string, string> = {}
    const savedIds: string[] = []

    for (const id of dirtyIds) {
      const choice = changes[id]
      try {
        await api(`/courses/${encodeURIComponent(id)}/automation`, {
          method: 'PUT',
          body: JSON.stringify({
            enabled: choice.enabled,
            interval_minutes: 120,
            auto_analyze: choice.auto_analyze,
          }),
        })
        savedIds.push(id)
      } catch (err) {
        nextErrors[id] = err instanceof Error ? err.message : '保存失败'
      }
    }

    setChanges(prev => {
      const next = {...prev}
      for (const id of savedIds) delete next[id]
      return next
    })
    setErrors(nextErrors)
    await refresh()
    setSaving(false)

    if (Object.keys(nextErrors).length === 0) {
      notify(`已保存 ${savedIds.length} 门课程的自动化设置`, 'success')
    } else {
      notify(`已保存 ${savedIds.length} 门，${Object.keys(nextErrors).length} 门保存失败`, 'danger')
    }
  }

  if (loading && !state) {
    return (
      <div className="wb-page">
        <SkeletonBlock className="h-8 w-40 mb-6" />
        <SkeletonBlock className="h-96 w-full" />
      </div>
    )
  }

  const enabledIds = courses.filter(c => selected(c.id).enabled).map(c => c.id)

  async function handleBackfill() {
    if (enabledIds.length === 0) return
    setBackfilling(true)
    try {
      const res = await api<{queued: string[]; skipped: string[]}>('/automations/backfill', {
        method: 'POST',
        body: JSON.stringify({course_ids: enabledIds}),
      })
      notify(
        res.queued.length > 0
          ? `已开始补齐 ${res.queued.length} 门关注课程的历史课次`
          : '关注课程当前已在获取中或无待补齐课次',
        'success',
      )
      await refresh()
    } catch (err) {
      notify(err instanceof Error ? err.message : '补齐历史课次失败', 'danger')
    } finally {
      setBackfilling(false)
    }
  }

  async function handleRunDue() {
    setRunningDue(true)
    try {
      await api('/automations/run-due', {method: 'POST'})
      notify('已检查到期关注的课程更新', 'success')
      await refresh()
    } catch (err) {
      notify(err instanceof Error ? err.message : '检查更新失败', 'danger')
    } finally {
      setRunningDue(false)
    }
  }

  return (
    <div className="wb-page wb-auto-page">
      <PageHeader
        title="课程自动化"
        meta={<StatusBadge tone="blue">已开启 {enabledCount} 门</StatusBadge>}
        actions={
          <div className="wb-inline-actions">
            {enabledIds.length > 0 && (
              <>
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary"
                  disabled={!state?.auth.logged_in || backfilling || dirtyIds.length > 0}
                  onClick={() => void handleBackfill()}
                >
                  <span>{backfilling ? '正在排队…' : '补齐历史课次'}</span>
                </button>
                <button
                  type="button"
                  className="wb-btn wb-btn-secondary"
                  disabled={!state?.auth.logged_in || runningDue}
                  onClick={() => void handleRunDue()}
                >
                  <span>{runningDue ? '检查中…' : '立即检查更新'}</span>
                </button>
              </>
            )}
            <button
              type="button"
              className="wb-btn wb-btn-secondary"
              disabled={!state?.auth.logged_in}
              onClick={() => void enqueueAction('/timetable/sync', '正在同步最新课表…')}
            >
              <RefreshCw size={14} aria-hidden="true" />
              <span>同步课表</span>
            </button>
          </div>
        }
      />

      {!state?.auth.logged_in && (
        <div className="wb-alert wb-alert-amber">
          <AlertTriangle size={15} aria-hidden="true" />
          <span>学校账号尚未登录。可先保存自动化设置，登录后会在上课次日起每 2 小时自动检查新回放。</span>
        </div>
      )}

      {courses.length === 0 ? (
        <EmptyState
          icon={<Timer size={28} />}
          title="还没有可配置的课程"
          description="同步本学期课程后，在这里批量选择需要自动获取与自动整理笔记的课程。"
        />
      ) : (
        <section className="wb-auto-card" aria-label="课程自动化列表">
          <div className="wb-auto-toolbar">
            <div className="wb-search-input">
              <Search size={15} aria-hidden="true" />
              <input
                type="search"
                value={query}
                onChange={e => setQuery(e.target.value)}
                placeholder="搜索课程或教师"
                aria-label="搜索自动化课程"
                disabled={saving}
              />
            </div>

            <label className="wb-auto-filter">
              <Checkbox
                checked={enabledOnly}
                onCheckedChange={val => setEnabledOnly(Boolean(val))}
                disabled={saving}
              />
              <span>只看已开启</span>
            </label>

            <div className="wb-auto-bulk">
              <button
                type="button"
                className="wb-btn wb-btn-ghost wb-btn-xs"
                disabled={saving || !filtered.some(c => !selected(c.id).enabled)}
                onClick={() =>
                  patchCourses(
                    filtered.map(c => c.id),
                    {enabled: true},
                  )
                }
              >
                {query || enabledOnly ? '全选当前' : '全选'}
              </button>
              <button
                type="button"
                className="wb-btn wb-btn-ghost wb-btn-xs"
                disabled={saving || !filtered.some(c => selected(c.id).enabled)}
                onClick={() =>
                  patchCourses(
                    filtered.map(c => c.id),
                    {enabled: false},
                  )
                }
              >
                {query || enabledOnly ? '取消当前' : '全不选'}
              </button>
            </div>
          </div>

          <div className="wb-auto-head-row" aria-hidden="true">
            <span>自动获取</span>
            <span>课程</span>
            <span>自动生成笔记</span>
          </div>

          <div className="wb-auto-rows">
            {filtered.length === 0 ? (
              <div className="wb-auto-empty">没有符合筛选条件的课程</div>
            ) : (
              filtered.map(course => {
                const choice = selected(course.id)
                const rule = ruleMap.get(course.id)
                const isDirty = Boolean(changes[course.id])
                const rowError = errors[course.id]

                return (
                  <div
                    key={course.id}
                    className={`wb-auto-row ${choice.enabled ? 'is-enabled' : ''}`}
                    onClick={e => {
                      if (
                        !saving &&
                        !(e.target as Element).closest(
                          'button,input,label,[role="checkbox"],[role="switch"]',
                        )
                      ) {
                        patchCourses([course.id], {enabled: !choice.enabled})
                      }
                    }}
                  >
                    <div className="wb-auto-cell-center">
                      <Checkbox
                        id={`auto-en-${course.id}`}
                        checked={choice.enabled}
                        disabled={saving}
                        onCheckedChange={val => patchCourses([course.id], {enabled: Boolean(val)})}
                        aria-label={`自动获取 ${course.name}`}
                      />
                    </div>

                    <div className="wb-auto-course">
                      <div className="wb-auto-course-title">
                        <label htmlFor={`auto-en-${course.id}`}>{course.name}</label>
                        {isDirty && <StatusBadge tone="amber">待保存</StatusBadge>}
                      </div>
                      <p>
                        {[course.teachers || course.code, course.recording_count == null
                          ? '尚未同步课次' : `${course.recording_count} 节回放`]
                          .filter(Boolean)
                          .join(' · ')}
                      </p>
                      {rowError ? (
                        <span className="wb-auto-error" role="alert">
                          {rowError}
                        </span>
                      ) : !isDirty && rule?.enabled ? (
                        <span className="wb-auto-state">
                          {rule.pending_count
                            ? `${rule.pending_count} 个课次待检查`
                            : rule.next_run
                              ? `下次检查 ${formatDateTime(rule.next_run)}`
                              : '等待后续课表'}
                        </span>
                      ) : null}
                    </div>

                    <div
                      className="wb-auto-cell-center"
                      title={!choice.enabled ? '请先开启自动获取' : undefined}
                      onClick={e => e.stopPropagation()}
                    >
                      <Switch
                        checked={choice.auto_analyze}
                        disabled={!choice.enabled || saving}
                        onCheckedChange={val =>
                          patchCourses([course.id], {auto_analyze: Boolean(val)})
                        }
                        aria-label={`为 ${course.name} 自动生成笔记`}
                      />
                    </div>
                  </div>
                )
              })
            )}
          </div>
        </section>
      )}

      {/* Floating Save Bar when draft has changes */}
      <AnimatePresence>
        {dirtyIds.length > 0 && (
          <motion.div
            className="wb-floating-savebar"
            initial={{y: 24, opacity: 0}}
            animate={{y: 0, opacity: 1}}
            exit={{y: 24, opacity: 0}}
            transition={{duration: 0.18, ease: [0.16, 1, 0.3, 1]}}
            role="region"
            aria-label="保存自动化更改"
          >
            <div>
              <strong>有 {dirtyIds.length} 门课程的待保存更改</strong>
              <span>{dirtyIds.some(id => changes[id]?.auto_analyze)
                ? '自动笔记会将新获取的字幕发送给已配置的模型，补齐历史课次也可能产生费用'
                : '保存后按课表从上课次日起每 2 小时检查新回放'}</span>
            </div>
            <div className="wb-floating-save-actions">
              <button
                type="button"
                className="wb-btn wb-btn-secondary wb-btn-sm"
                disabled={saving}
                onClick={() => {
                  setChanges({})
                  setErrors({})
                }}
              >
                撤销更改
              </button>
              <button
                type="button"
                className="wb-btn wb-btn-primary wb-btn-sm"
                disabled={saving}
                onClick={() => void saveChanges()}
              >
                {saving ? '正在保存…' : '保存更改'}
              </button>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </div>
  )
}
