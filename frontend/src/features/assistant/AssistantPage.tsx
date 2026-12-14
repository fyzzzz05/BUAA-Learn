import {useCallback, useEffect, useMemo, useRef, useState} from 'react'
import {AnimatePresence, motion} from 'motion/react'
import {
  ArrowUp,
  ArrowUpRight,
  BookOpen,
  Check,
  ChevronRight,
  ClipboardCheck,
  Copy,
  GraduationCap,
  History,
  Map as MapIcon,
  MessageCircle,
  Paperclip,
  Play,
  Plus,
  RefreshCw,
  RotateCcw,
  ShieldCheck,
  Square,
  X,
} from 'lucide-react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import {courseHref} from '@/app/router'
import {AssistantBlocks} from './AssistantBlocks'
import type {
  AssistantCitation,
  AssistantContextPayload,
  AssistantRunSnapshot,
  AssistantScope,
  AssistantTurn,
  AssistantUIBlock,
  AssistantUsagePayload,
} from '@/app/types'
import {SearchSelect, type SelectOption} from '@/shared/ui/search-select'
import {formatClock, formatDateTime} from '@/shared/lib/format'
import {
  EmptyState,
  SkeletonBlock,
  SlideOverDrawer,
  StatusBadge,
} from '@/shared/ui/workbench'

const SOURCE_TYPES: Record<string, string> = {
  courseware: '课件',
  diagram_ocr: '图表 OCR',
  transcript: '课堂原话',
  ppt_ocr: 'PPT 截图',
  platform_chapter: '智学北航摘要',
  platform_summary: '智学北航精要',
  lesson_note: '时间轴笔记',
  lesson_task: '作业与考核',
  attachment: '附件',
}

const STEP_LABELS: Record<string, string> = {
  lesson_brief: '读取课堂速览与智学摘要',
  course_digest: '梳理整门课知识地图',
  course_deadlines: '汇总作业与考核提醒',
  search: '检索课堂原文',
  slide: '读取课件页',
  transcript: '核对课堂原话',
  outline: '读取整讲提纲',
  lesson_sections: '整理课堂分段概要',
  platform_chapters: '读取智学北航课堂摘要',
  attachment: '读取上传附件',
  lessons: '查询课次目录',
  ppt: '核对 PPT 截图',
  course_outline: '读取课程提纲',
  evidence: '恢复引用原文',
  request_course_materials: '请求补充课程资料',
}

const PHASE_LABELS: Record<string, string> = {
  routing: '正在理解问题范围…',
  retrieval: '正在检索本地课堂资料…',
  answer: '正在整理结构化回答…',
  review: '正在核对出处与原话…',
}

interface DraftAttachment {
  name: string
  data: string
}

function formatCitationBadge(cite: AssistantCitation): string {
  if (cite.type === 'attachment') {
    return `${cite.filename || '附件'}${cite.page ? ` · P.${cite.page}` : ''}`
  }
  const kind = SOURCE_TYPES[cite.type] || '出处'
  const lessonName = cite.lesson || cite.lesson_title
  if (cite.type === 'platform_summary' || cite.type === 'lesson_task') {
    return lessonName ? `${kind} · ${lessonName}` : kind
  }
  if (
    cite.type === 'transcript' ||
    cite.type === 'ppt_ocr' ||
    cite.type === 'platform_chapter' ||
    cite.type === 'lesson_note'
  ) {
    const t = cite.start !== undefined ? formatClock(cite.start) : ''
    const shot = cite.screenshot_page ? ` · P.${cite.screenshot_page}` : ''
    return `${kind} ${t}${shot}`.trim()
  }
  if (cite.slide) return `${kind} P.${cite.slide}`
  return kind
}

function makeUuid(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID()
  }
  return 'xxxxxxxx-xxxx-4xxx-yxxx-xxxxxxxxxxxx'.replace(/[xy]/g, ch => {
    const r = (Math.random() * 16) | 0
    return (ch === 'x' ? r : (r & 0x3) | 0x8).toString(16)
  })
}

function readFileBase64(file: File): Promise<DraftAttachment> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader()
    reader.onload = () => {
      const raw = String(reader.result || '')
      resolve({name: file.name, data: raw.split(',', 2)[1] || ''})
    }
    reader.onerror = () => reject(new Error(`无法读取附件「${file.name}」`))
    reader.readAsDataURL(file)
  })
}

export function AssistantPage({
  initialScope,
  initialLessonId,
  initialRange,
  onNavigate,
}: {
  initialScope?: string
  initialLessonId?: string
  initialRange?: {start: number; end: number} | null
  onNavigate: (href: string) => void
}) {
  const {state, notify, login, refresh} = useApp()
  const [context, setContext] = useState<AssistantContextPayload | null>(null)
  const [loading, setLoading] = useState(true)
  const [loadError, setLoadError] = useState('')

  const [selectedScope, setSelectedScope] = useState(initialScope || '')
  const [selectedModel, setSelectedModel] = useState('')
  const [conversationId, setConversationId] = useState<string>(() => makeUuid())
  const [turns, setTurns] = useState<AssistantTurn[]>([])
  const [question, setQuestion] = useState('')
  const [attachments, setAttachments] = useState<DraftAttachment[]>([])
  const [replayRange, setReplayRange] = useState<{start: number; end: number} | null>(
    initialRange ?? null,
  )

  const [activeRun, setActiveRun] = useState<AssistantRunSnapshot | null>(null)
  const [usage, setUsage] = useState<AssistantUsagePayload | null>(null)
  const [activeCitation, setActiveCitation] = useState<{
    turnId: string
    citation: AssistantCitation
  } | null>(null)
  const [lightboxSlide, setLightboxSlide] = useState<{url: string; title: string} | null>(null)
  const [historyOpen, setHistoryOpen] = useState(false)
  const [copiedId, setCopiedId] = useState<string | null>(null)
  const [decidingMaterial, setDecidingMaterial] = useState<string | null>(null)

  const scrollRef = useRef<HTMLDivElement>(null)
  const composerRef = useRef<HTMLTextAreaElement>(null)
  const inspectorVideoRef = useRef<HTMLVideoElement>(null)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const eventSourceRef = useRef<EventSource | null>(null)

  const owner = state?.auth.profile?.owner || ''
  const modelReady = Boolean(state?.model.ready)

  const closeStream = useCallback(() => {
    if (eventSourceRef.current) {
      eventSourceRef.current.close()
      eventSourceRef.current = null
    }
  }, [])

  const loadContext = useCallback(async () => {
    if (!owner) {
      setLoading(false)
      return
    }
    setLoading(true)
    setLoadError('')
    try {
      const data = await api<AssistantContextPayload>('/assistant')
      setContext(data)

      // Pick default scope
      setSelectedScope(prev => {
        if (initialScope && data.scopes.some(s => s.id === initialScope)) return initialScope
        if (prev && data.scopes.some(s => s.id === prev)) return prev
        return data.scopes[0]?.id || ''
      })

      setSelectedModel(prev => {
        if (prev && data.models.some(m => m.id === prev)) return prev
        return data.models[0]?.id || ''
      })

      // Check for an in-flight run
      const runsRes = await api<{runs: AssistantRunSnapshot[]}>('/assistant/runs').catch(() => ({
        runs: [],
      }))
      const live = runsRes.runs.find(r => r.status === 'queued' || r.status === 'running')
      if (live) {
        setActiveRun(live)
      }
    } catch (err) {
      setLoadError(err instanceof Error ? err.message : '无法读取本地课程资料')
    } finally {
      setLoading(false)
    }
  }, [owner, initialScope])

  useEffect(() => {
    void loadContext()
    return () => closeStream()
  }, [loadContext, closeStream])

  // Subscribe to SSE updates whenever activeRun is running/queued
  useEffect(() => {
    if (!activeRun || (activeRun.status !== 'queued' && activeRun.status !== 'running')) {
      closeStream()
      return
    }
    closeStream()
    const es = new EventSource(`/api/assistant/runs/${encodeURIComponent(activeRun.id)}/events`)
    eventSourceRef.current = es

    es.onmessage = event => {
      try {
        const snapshot = JSON.parse(event.data) as AssistantRunSnapshot
        setActiveRun(snapshot)
        if (snapshot.status !== 'queued' && snapshot.status !== 'running') {
          es.close()
          eventSourceRef.current = null
          const rec = snapshot.result ?? snapshot.record
          if (rec) {
            setTurns(prev => [...prev.filter(t => t.id !== rec.id), rec])
            setActiveRun(null)
            void loadContext()
          } else if (snapshot.status === 'failed') {
            setActiveRun(null)
            notify(snapshot.error || '问答执行失败', 'danger')
          } else if (snapshot.status === 'cancelled') {
            setActiveRun(null)
          }
        }
      } catch {
        // Ignore keepalive frames
      }
    }

    es.onerror = () => {
      es.close()
      eventSourceRef.current = null
    }

    return () => {
      es.close()
    }
  }, [activeRun?.id, activeRun?.status, closeStream, loadContext, notify])

  // Fetch usage when scope or conversation changes
  useEffect(() => {
    if (!owner || !selectedScope) return
    const params = new URLSearchParams({scope: selectedScope})
    if (turns.length > 0 && /^[a-f0-9-]{36}$/.test(conversationId)) {
      params.set('conversation', conversationId)
    }
    void api<AssistantUsagePayload>(`/assistant/usage?${params.toString()}`)
      .then(setUsage)
      .catch(() => setUsage(null))
  }, [owner, selectedScope, conversationId, turns.length])

  // Auto-scroll chat on new turns
  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight
    }
  }, [turns.length, activeRun?.progress?.steps?.length])

  // Build grouped Base UI Combobox options for scope selection
  const {scopeGroups, scopeOptions} = useMemo(() => {
    const scopes = context?.scopes ?? []
    const courseMap = new Map<string, {id: string; label: string; lessons: AssistantScope[]}>()

    for (const s of scopes) {
      const cid = s.course_id || s.course
      if (!courseMap.has(cid)) {
        courseMap.set(cid, {id: cid, label: s.course, lessons: []})
      }
      courseMap.get(cid)!.lessons.push(s)
    }

    const groups = [...courseMap.values()].map(g => ({
      id: g.id,
      label: g.label,
      description: `${Math.max(1, g.lessons.length - 1)} 讲已索引`,
    }))

    const options: SelectOption[] = scopes.map(s => {
      const isCourse = s.id.startsWith('course:')
      return {
        value: s.id,
        label: isCourse ? '整门课（跨已索引课次）' : s.label,
        displayLabel: isCourse ? s.course : `${s.course} · ${s.label}`,
        description: isCourse ? `${s.lessons.length} 讲可检索` : s.course,
        group: s.course_id || s.course,
        badge: isCourse ? '跨课次' : '单讲',
      }
    })

    return {scopeGroups: groups, scopeOptions: options}
  }, [context?.scopes])

  const modelOptions = useMemo<SelectOption[]>(
    () =>
      (context?.models ?? []).map(m => ({
        value: m.id,
        label: m.label || m.id,
      })),
    [context?.models],
  )

  const historyGroups = useMemo(() => {
    const history = context?.history ?? []
    const byConv = new Map<string, AssistantTurn[]>()
    for (const turn of history) {
      const key = turn.conversation || turn.id
      if (!byConv.has(key)) byConv.set(key, [])
      byConv.get(key)!.push(turn)
    }
    return [...byConv.entries()].map(([convId, list]) => {
      const ordered = [...list].reverse()
      return {
        id: convId,
        title: ordered[0]?.question || '历史问答',
        scope: ordered[0]?.scope || '',
        scopeLabel: ordered[0]?.scope_label || ordered[0]?.course || '',
        updatedAt: ordered[ordered.length - 1]?.created_at || '',
        turns: ordered,
      }
    })
  }, [context?.history])

  async function handleSend(promptOverride?: string) {
    const text = (promptOverride ?? question).trim()
    if (!text || !selectedScope || !modelReady || activeRun) return

    setQuestion('')
    const currentAttachments = attachments
    setAttachments([])

    try {
      const run = await api<AssistantRunSnapshot>('/assistant/runs', {
        method: 'POST',
        body: JSON.stringify({
          scope: selectedScope,
          question: text,
          conversation: conversationId,
          model: selectedModel || undefined,
          entry_lesson: initialLessonId || undefined,
          replay_range: replayRange || undefined,
          attachments: currentAttachments.length ? currentAttachments : undefined,
        }),
      })
      setActiveRun(run)
    } catch (err) {
      setQuestion(text)
      notify(err instanceof Error ? err.message : '发起提问失败', 'danger')
    }
  }

  async function handleStop() {
    if (!activeRun) return
    try {
      await api(`/assistant/runs/${encodeURIComponent(activeRun.id)}/cancel`, {method: 'POST'})
      closeStream()
      setActiveRun(null)
      notify('已停止当前问答')
    } catch (err) {
      notify(err instanceof Error ? err.message : '停止失败', 'danger')
    }
  }

  async function handleResume(runId: string) {
    try {
      const resumed = await api<AssistantRunSnapshot>(
        `/assistant/runs/${encodeURIComponent(runId)}/resume`,
        {method: 'POST'},
      )
      setActiveRun(resumed)
    } catch (err) {
      notify(err instanceof Error ? err.message : '无法继续问答', 'danger')
    }
  }

  async function handleMaterialDecision(turnId: string, approve: boolean) {
    setDecidingMaterial(turnId)
    try {
      await api(`/assistant/materials/${encodeURIComponent(turnId)}`, {
        method: 'POST',
        body: JSON.stringify({approve}),
      })
      notify(approve ? '已开始补充所缺课堂材料…' : '已跳过补充材料')
      await loadContext()
    } catch (err) {
      notify(err instanceof Error ? err.message : '处理失败', 'danger')
    } finally {
      setDecidingMaterial(null)
    }
  }

  async function handleFileSelect(e: React.ChangeEvent<HTMLInputElement>) {
    const files = Array.from(e.target.files ?? [])
    e.target.value = ''
    for (const file of files.slice(0, 4 - attachments.length)) {
      if (file.size > 8 * 1024 * 1024) {
        notify(`附件「${file.name}」超过 8MB 限制`, 'danger')
        continue
      }
      try {
        const parsed = await readFileBase64(file)
        setAttachments(prev => [...prev, parsed])
      } catch (err) {
        notify(err instanceof Error ? err.message : '读取附件失败', 'danger')
      }
    }
  }

  function startNewChat() {
    closeStream()
    setActiveRun(null)
    setActiveCitation(null)
    setTurns([])
    setConversationId(makeUuid())
  }

  function loadHistoryConversation(group: (typeof historyGroups)[number]) {
    closeStream()
    setActiveRun(null)
    setActiveCitation(null)
    setConversationId(group.id)
    setTurns(group.turns)
    if (group.scope && context?.scopes.some(s => s.id === group.scope)) {
      setSelectedScope(group.scope)
    }
    setHistoryOpen(false)
  }

  function copyTurnAnswer(turn: AssistantTurn) {
    const plain = (turn.answer.sections ?? []).map(s => s.text).join('\n\n')
    void navigator.clipboard.writeText(plain).then(() => {
      setCopiedId(turn.id)
      window.setTimeout(() => setCopiedId(null), 1800)
    })
  }

  function handleAskRange(lessonId: string, start: number, end: number, promptHint?: string) {
    const lessonScope = `lesson:${lessonId}`
    if (context?.scopes.some(s => s.id === lessonScope)) {
      setSelectedScope(lessonScope)
    }
    const safeStart = Math.max(0, Math.floor(start))
    const safeEnd = Math.max(safeStart + 10, Math.ceil(end))
    setReplayRange({start: safeStart, end: safeEnd})
    if (promptHint && !question.trim()) {
      setQuestion(`请详细讲一下「${promptHint}」这部分的关键内容和老师是怎么解释的？`)
    }
    window.requestAnimationFrame(() => composerRef.current?.focus())
  }

  function handleSwitchLessonScope(lessonId: string) {
    const lessonScope = `lesson:${lessonId}`
    if (context?.scopes.some(s => s.id === lessonScope)) {
      setSelectedScope(lessonScope)
      setReplayRange(null)
    }
    window.requestAnimationFrame(() => composerRef.current?.focus())
  }

  function handleJumpToLesson(courseId: string, lessonId: string, start?: number | null) {
    onNavigate(courseHref(courseId, lessonId, start))
  }

  async function handleToggleTask(taskId: string, done: boolean) {
    await api(`/tasks/${encodeURIComponent(taskId)}`, {
      method: 'PATCH',
      body: JSON.stringify({done}),
    })
    void refresh()
  }

  async function handleRevealPractice(recordId: string) {
    try {
      const revealed = await api<{
        record_id: string
        answer: AssistantTurn['answer']
        citations: Record<string, AssistantCitation>
        ui_blocks: AssistantUIBlock[]
      }>(`/assistant/practice/${encodeURIComponent(recordId)}/reveal`, {method: 'POST'})
      setTurns(prev =>
        prev.map(t =>
          t.id === recordId
            ? {
                ...t,
                answer: revealed.answer,
                citations: revealed.citations,
                ui_blocks: revealed.ui_blocks,
                practice_answers_hidden: false,
              }
            : t,
        ),
      )
    } catch (err) {
      notify(err instanceof Error ? err.message : '暂时无法揭晓参考答案', 'danger')
    }
  }

  const currentScopeObj = context?.scopes.find(s => s.id === selectedScope)
  const scenarioCards = currentScopeObj
    ? currentScopeObj.id.startsWith('course:')
      ? [
          {
            icon: MapIcon,
            title: '整门课知识地图',
            desc: '按周串联已学章节脉络，一眼看懂整门课主线',
            prompt: `请按上课顺序整理《${currentScopeObj.course}》目前的知识地图与核心主线，每讲用简洁要点概括。`,
          },
          {
            icon: ClipboardCheck,
            title: '作业与考核清单',
            desc: '汇总布置过的作业、截止时间、提交平台与考核方式',
            prompt: `请帮我汇总《${currentScopeObj.course}》目前所有作业、截止时间、提交平台以及期末考核要求。`,
          },
          {
            icon: BookOpen,
            title: '最近一讲速览',
            desc: '结合智学北航摘要与笔记，30 秒回顾上节课重点',
            prompt: '请直接概括最近一节课讲了哪些核心内容和重点概念。',
          },
          {
            icon: GraduationCap,
            title: '考前自测出题',
            desc: '基于课堂重点生成 3 道练习题，先隐藏答案方便自测',
            prompt: '请根据本课程已整理的重点内容出 3 道概念自测题，先不要显示参考答案。',
          },
        ]
      : [
          {
            icon: BookOpen,
            title: '本讲 30 秒速览',
            desc: '按讲授顺序看清整节课章节概要，不必逐句翻字幕',
            prompt: '请给我整理这一讲的课堂分段概览与核心重点。',
          },
          {
            icon: ClipboardCheck,
            title: '本讲作业与提醒',
            desc: '确认老师课上有没有口头布置作业或强调考试重点',
            prompt: '这节课老师布置了哪些作业、任务或强调了哪些考核注意事项？',
          },
          {
            icon: MapIcon,
            title: '核心概念拆解',
            desc: '用通俗语言串讲本节几个最关键的概念与区别',
            prompt: '这节课最核心的几个概念分别是什么？它们之间有什么联系和区别？',
          },
          {
            icon: GraduationCap,
            title: '本讲自测小练',
            desc: '基于本节课内容出 3 道自测题，先藏答案防剧透',
            prompt: '根据这节课的重点出 3 道复习自测题，先隐藏答案让我自己想。',
          },
        ]
    : []

  const contextUsed = usage?.context_tokens ?? usage?.context_used ?? 0
  const contextPct =
    usage?.context_window && contextUsed
      ? Math.min(100, Math.round((contextUsed / usage.context_window) * 100))
      : 0

  return (
    <div className={`wb-assistant-shell ${activeCitation ? 'has-inspector' : ''}`}>
      {/* Main Conversation Column */}
      <div className="wb-assistant-main">
        <div className="wb-assistant-bar">
          <div className="wb-assistant-bar-left">
            {currentScopeObj && (
              <span className="wb-assistant-scope-caption">
                {currentScopeObj.course}
                {!currentScopeObj.id.startsWith('course:') ? ` · ${currentScopeObj.label}` : ''}
              </span>
            )}
          </div>
          <div className="wb-assistant-bar-right">
            <button type="button" className="wb-btn wb-btn-ghost wb-btn-sm" onClick={startNewChat}>
              <Plus size={14} aria-hidden="true" />
              <span>新对话</span>
            </button>
            <button
              type="button"
              className="wb-btn wb-btn-secondary wb-btn-sm"
              onClick={() => setHistoryOpen(true)}
            >
              <History size={14} aria-hidden="true" />
              <span>对话历史</span>
              {historyGroups.length > 0 && (
                <span className="wb-mono-badge">{historyGroups.length}</span>
              )}
            </button>
          </div>
        </div>

        <div className="wb-assistant-scroll" ref={scrollRef}>
          <div className="wb-assistant-container">
            {!owner ? (
              <EmptyState
                icon={<MessageCircle size={28} />}
                title="登录后使用学习助手"
                description="登录北航账号并同步课次材料后，可基于本地课堂字幕与课件提问。"
                action={
                  <button type="button" className="wb-btn wb-btn-primary" onClick={() => void login()}>
                    登录北航 SSO
                  </button>
                }
              />
            ) : loading ? (
              <div className="wb-skeleton-stack py-10">
                <SkeletonBlock className="h-8 w-56 mx-auto" />
                <SkeletonBlock className="h-24 w-full mt-4" />
              </div>
            ) : loadError ? (
              <EmptyState
                icon={<MessageCircle size={28} />}
                title="暂时无法读取本地索引"
                description={loadError}
                action={
                  <button
                    type="button"
                    className="wb-btn wb-btn-secondary"
                    onClick={() => void loadContext()}
                  >
                    <RefreshCw size={14} aria-hidden="true" />
                    <span>重试</span>
                  </button>
                }
              />
            ) : (context?.scopes.length ?? 0) === 0 ? (
              <EmptyState
                icon={<MessageCircle size={28} />}
                title="暂无已索引课次"
                description="进入任意有回放的课次获取课堂材料，保存字幕后应用会自动建立本地索引。"
                action={
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary"
                    onClick={() => onNavigate('#/courses')}
                  >
                    去本学期课程获取材料
                  </button>
                }
              />
            ) : turns.length === 0 && !activeRun ? (
              <div className="wb-assistant-welcome">
                <div className="wb-welcome-icon" aria-hidden="true">
                  <MessageCircle size={24} />
                </div>
                <h2>北航课堂学习助手</h2>
                <p>优先结合智学北航摘要、本地笔记与作业记录作答；需要核实原话或课件时，再随时点开出处。</p>

                {!modelReady ? (
                  <button
                    type="button"
                    className="wb-btn wb-btn-primary"
                    onClick={() => onNavigate('#/settings')}
                  >
                    先配置学习模型
                  </button>
                ) : (
                  scenarioCards.length > 0 && (
                    <div className="wb-scenario-grid">
                      {scenarioCards.map(card => {
                        const Icon = card.icon
                        return (
                          <button
                            key={card.title}
                            type="button"
                            className="wb-scenario-card"
                            onClick={() => void handleSend(card.prompt)}
                          >
                            <span className="wb-scenario-icon" aria-hidden="true">
                              <Icon size={17} />
                            </span>
                            <span className="wb-scenario-body">
                              <strong>{card.title}</strong>
                              <small>{card.desc}</small>
                            </span>
                            <ArrowUpRight size={14} className="wb-scenario-arrow" aria-hidden="true" />
                          </button>
                        )
                      })}
                    </div>
                  )
                )}
              </div>
            ) : (
              <div className="wb-chat-thread">
                {turns.map(turn => {
                  const steps = turn.progress?.steps ?? []
                  const sections = turn.answer?.sections ?? []
                  return (
                    <article key={turn.id} className="wb-chat-turn">
                      <div className="wb-user-msg-wrap">
                        {turn.attachments && turn.attachments.length > 0 && (
                          <div className="wb-msg-files">
                            {turn.attachments.map(name => (
                              <span key={name}>{name}</span>
                            ))}
                          </div>
                        )}
                        <div className="wb-user-bubble">{turn.question}</div>
                      </div>

                      {steps.length > 0 && (
                        <details className="wb-trace-card">
                          <summary>
                            <ChevronRight size={14} className="wb-tl-chevron" aria-hidden="true" />
                            <span>检索过程 · {steps.length} 步</span>
                          </summary>
                          <ol className="wb-trace-list">
                            {steps.map((st, idx) => (
                              <li key={idx}>
                                <strong>{st.label || STEP_LABELS[st.tool || ''] || st.tool || '检索资料'}</strong>
                                {(st.hint || st.count !== undefined) && (
                                  <span>{st.hint || `命中 ${st.count} 项`}</span>
                                )}
                              </li>
                            ))}
                          </ol>
                        </details>
                      )}

                      <div className="wb-answer-card">
                        {turn.coverage_notice && (
                          <div className="wb-answer-notice">{turn.coverage_notice}</div>
                        )}

                        {turn.ui_blocks && turn.ui_blocks.length > 0 ? (
                          <AssistantBlocks
                            blocks={turn.ui_blocks}
                            callbacks={{
                              turnId: turn.id,
                              citations: turn.citations ?? {},
                              activeCitationId:
                                activeCitation?.turnId === turn.id
                                  ? activeCitation.citation.id
                                  : undefined,
                              courseId: turn.course_id || currentScopeObj?.course_id,
                              formatBadge: formatCitationBadge,
                              onSelectCitation: cite =>
                                setActiveCitation({turnId: turn.id, citation: cite}),
                              onOpenLightbox: setLightboxSlide,
                              onAskRange: handleAskRange,
                              onSwitchLessonScope: handleSwitchLessonScope,
                              onJumpToLesson: handleJumpToLesson,
                              onToggleTask: handleToggleTask,
                              onRevealPractice: handleRevealPractice,
                            }}
                          />
                        ) : turn.lesson_sections && turn.lesson_sections.length > 0 ? (
                          <ol className="wb-answer-timeline">
                            {sections.map((sec, idx) => {
                              const meta = turn.lesson_sections?.find(s => s.section_index === idx)
                              const [heading, ...rest] = sec.text.split('\n')
                              const hasHeading = rest.length > 0 && heading.length <= 60
                              const bodyText = hasHeading ? rest.join('\n') : sec.text
                              const cites = (sec.evidence_ids ?? [])
                                .map(id => turn.citations?.[id])
                                .filter((c): c is AssistantCitation => Boolean(c))

                              return (
                                <li key={idx} className="wb-answer-tl-item">
                                  <div className="wb-answer-tl-head">
                                    {meta && (
                                      <time className="wb-tl-range">
                                        {formatClock(meta.start)}–{formatClock(meta.end)}
                                      </time>
                                    )}
                                    {cites[0] && (
                                      <button
                                        type="button"
                                        className={`wb-soft-cite ${
                                          activeCitation?.turnId === turn.id &&
                                          activeCitation.citation.id === cites[0].id
                                            ? 'is-active'
                                            : ''
                                        }`}
                                        onClick={() =>
                                          setActiveCitation({turnId: turn.id, citation: cites[0]})
                                        }
                                      >
                                        核对出处
                                      </button>
                                    )}
                                  </div>
                                  {hasHeading && <h4>{heading}</h4>}
                                  <p>{bodyText}</p>
                                </li>
                              )
                            })}
                          </ol>
                        ) : (
                          sections.map((sec, idx) => {
                            const cites = (sec.evidence_ids ?? [])
                              .map(id => turn.citations?.[id])
                              .filter((c): c is AssistantCitation => Boolean(c))

                            return (
                              <div key={idx} className="wb-answer-block">
                                <p>{sec.text}</p>
                                {cites.length > 0 && (
                                  <div className="wb-answer-cites">
                                    {cites.map(cite => {
                                      const isSelected =
                                        activeCitation?.turnId === turn.id &&
                                        activeCitation.citation.id === cite.id
                                      return (
                                        <button
                                          key={cite.id}
                                          type="button"
                                          className={`wb-amber-pill ${isSelected ? 'is-active' : ''}`}
                                          onClick={() =>
                                            setActiveCitation({turnId: turn.id, citation: cite})
                                          }
                                        >
                                          {formatCitationBadge(cite)}
                                        </button>
                                      )
                                    })}
                                  </div>
                                )}
                              </div>
                            )
                          })
                        )}

                        {turn.answer?.insufficient && (
                          <p className="wb-answer-insufficient">{turn.answer.insufficient}</p>
                        )}

                        {turn.material_request && turn.material_request.status === 'pending' && (
                          <div className="wb-material-card">
                            <strong>需要补充课堂材料以完整回答</strong>
                            {turn.material_request.lessons && (
                              <ul>
                                {turn.material_request.lessons.map(l => (
                                  <li key={l.id}>
                                    <span>{l.title}</span>
                                    {l.missing?.length ? <small>缺少 {l.missing.join(' / ')}</small> : null}
                                  </li>
                                ))}
                              </ul>
                            )}
                            <div className="wb-material-actions">
                              <button
                                type="button"
                                className="wb-btn wb-btn-primary wb-btn-sm"
                                disabled={decidingMaterial === turn.id}
                                onClick={() => void handleMaterialDecision(turn.id, true)}
                              >
                                补充并继续
                              </button>
                              <button
                                type="button"
                                className="wb-btn wb-btn-secondary wb-btn-sm"
                                disabled={decidingMaterial === turn.id}
                                onClick={() => void handleMaterialDecision(turn.id, false)}
                              >
                                暂不获取
                              </button>
                            </div>
                          </div>
                        )}

                        <div className="wb-answer-footer">
                          <div className="wb-answer-footer-left">
                            <button
                              type="button"
                              className="wb-btn wb-btn-ghost wb-btn-xs"
                              onClick={() => copyTurnAnswer(turn)}
                            >
                              {copiedId === turn.id ? <Check size={13} /> : <Copy size={13} />}
                              <span>{copiedId === turn.id ? '已复制' : '复制'}</span>
                            </button>
                            {turn.source_summary && turn.source_summary.length > 0 && (
                              <span className="wb-answer-source-meta">
                                <ShieldCheck size={12} aria-hidden="true" />
                                <span>
                                  {turn.source_summary.join(' · ')}
                                  {turn.coverage_meta?.unindexed
                                    ? ` · ${turn.coverage_meta.unindexed} 讲未抓取`
                                    : ''}
                                </span>
                              </span>
                            )}
                          </div>
                          {turn.model && <span className="wb-mono-meta">{turn.model}</span>}
                        </div>
                      </div>
                    </article>
                  )
                })}

                {/* Active streaming / interrupted run */}
                {activeRun && (
                  <article className="wb-chat-turn">
                    {activeRun.question && (
                      <div className="wb-user-msg-wrap">
                        <div className="wb-user-bubble">{activeRun.question}</div>
                      </div>
                    )}
                    <div className="wb-live-progress-card">
                      <div className="wb-live-progress-head">
                        <span className="wb-live-dot" aria-hidden="true" />
                        <strong>
                          {activeRun.status === 'interrupted'
                            ? '上次问答因本地服务重启中断'
                            : PHASE_LABELS[activeRun.progress?.phase || ''] || '正在检索本地课堂资料…'}
                        </strong>
                        {activeRun.status === 'interrupted' && (
                          <button
                            type="button"
                            className="wb-btn wb-btn-secondary wb-btn-xs"
                            onClick={() => void handleResume(activeRun.id)}
                          >
                            <RotateCcw size={12} aria-hidden="true" />
                            <span>继续问答</span>
                          </button>
                        )}
                      </div>
                      {(activeRun.progress?.steps ?? []).length > 0 && (
                        <ol className="wb-trace-list">
                          {activeRun.progress!.steps!.map((st, idx) => (
                            <li key={idx}>
                              <strong>{st.label || STEP_LABELS[st.tool || ''] || st.tool}</strong>
                              {st.hint && <span>{st.hint}</span>}
                            </li>
                          ))}
                        </ol>
                      )}
                    </div>
                  </article>
                )}
              </div>
            )}
          </div>
        </div>

        {/* Bottom Floating Composer */}
        {owner && (context?.scopes.length ?? 0) > 0 && (
          <div className="wb-composer-dock">
            <div className="wb-composer-shell">
              {(replayRange || attachments.length > 0) && (
                <div className="wb-composer-chips">
                  {replayRange && (
                    <span className="wb-composer-chip">
                      范围 {formatClock(replayRange.start)}–{formatClock(replayRange.end)}
                      <button
                        type="button"
                        onClick={() => setReplayRange(null)}
                        aria-label="移除时间范围"
                      >
                        <X size={12} />
                      </button>
                    </span>
                  )}
                  {attachments.map((att, idx) => (
                    <span key={`${att.name}-${idx}`} className="wb-composer-chip">
                      {att.name}
                      <button
                        type="button"
                        onClick={() => setAttachments(prev => prev.filter((_, i) => i !== idx))}
                        aria-label={`移除附件 ${att.name}`}
                      >
                        <X size={12} />
                      </button>
                    </span>
                  ))}
                </div>
              )}

              <textarea
                ref={composerRef}
                value={question}
                onChange={e => setQuestion(e.target.value)}
                onKeyDown={e => {
                  if (e.key === 'Enter' && !e.shiftKey && !e.nativeEvent.isComposing) {
                    e.preventDefault()
                    void handleSend()
                  }
                }}
                placeholder={modelReady ? '围绕课程或单讲内容提问…' : '请先在「模型与设置」配置模型服务'}
                disabled={!modelReady || Boolean(activeRun)}
                rows={2}
              />

              <div className="wb-composer-toolbar">
                <input
                  ref={fileInputRef}
                  type="file"
                  accept=".pdf,.txt,.md,.csv"
                  multiple
                  hidden
                  onChange={e => void handleFileSelect(e)}
                />
                <button
                  type="button"
                  className="wb-icon-btn"
                  disabled={!modelReady || Boolean(activeRun) || attachments.length >= 4}
                  onClick={() => fileInputRef.current?.click()}
                  aria-label="添加附件"
                  title="附加 PDF / TXT / MD / CSV"
                >
                  <Paperclip size={16} />
                </button>

                <div className="wb-composer-scope">
                  <SearchSelect
                    id="assistant-scope-select"
                    name="scope"
                    label="问答范围"
                    placeholder="选择课程或课次"
                    value={selectedScope}
                    options={scopeOptions}
                    groups={scopeGroups}
                    popupSide="top"
                    compact
                    resetSearchOnClose
                    onChange={val => {
                      if (val) setSelectedScope(val)
                    }}
                  />
                </div>

                <div className="wb-composer-right">
                  {modelOptions.length > 0 && (
                    <div className="wb-composer-model">
                      <SearchSelect
                        id="assistant-model-select"
                        name="model"
                        label="模型"
                        placeholder="选择模型"
                        value={selectedModel}
                        options={modelOptions}
                        popupSide="top"
                        popupAlign="end"
                        compact
                        onChange={val => {
                          if (val) setSelectedModel(val)
                        }}
                      />
                    </div>
                  )}

                  {activeRun && (activeRun.status === 'queued' || activeRun.status === 'running') ? (
                    <button
                      type="button"
                      className="wb-send-btn is-stop"
                      onClick={() => void handleStop()}
                      aria-label="停止回答"
                    >
                      <Square size={14} fill="currentColor" />
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="wb-send-btn"
                      disabled={!modelReady || !question.trim() || !selectedScope}
                      onClick={() => void handleSend()}
                      aria-label="发送问题"
                    >
                      <ArrowUp size={16} />
                    </button>
                  )}
                </div>
              </div>
            </div>

            <div className="wb-usage-strip">
              <span>
                <i
                  className="wb-usage-ring"
                  style={{'--pct': `${contextPct}%`} as React.CSSProperties}
                  aria-hidden="true"
                />
                上下文 {contextPct > 0 ? `${contextPct}%` : '—'}
              </span>
              {usage?.total_tokens ? (
                <span>本次对话 {usage.total_tokens.toLocaleString('zh-CN')} tokens</span>
              ) : null}
            </div>
          </div>
        )}
      </div>

      {/* Right Pane: Citation Evidence Drawer */}
      <AnimatePresence>
        {activeCitation && (
          <motion.aside
            className="wb-assistant-inspector"
            aria-label="出处核对"
            initial={{width: 0, opacity: 0}}
            animate={{width: 368, opacity: 1}}
            exit={{width: 0, opacity: 0}}
            transition={{duration: 0.2, ease: [0.16, 1, 0.3, 1]}}
          >
            <div className="wb-inspector-inner">
              <div className="wb-inspector-head">
                <StatusBadge tone="amber">
                  {SOURCE_TYPES[activeCitation.citation.type] || '出处核对'}
                </StatusBadge>
                {activeCitation.citation.start !== undefined && (
                  <span className="wb-mono-num">
                    {formatClock(activeCitation.citation.start)}
                    {activeCitation.citation.end ? `–${formatClock(activeCitation.citation.end)}` : ''}
                  </span>
                )}
                <button
                  type="button"
                  className="wb-icon-btn"
                  onClick={() => setActiveCitation(null)}
                  aria-label="关闭出处面板"
                >
                  <X size={15} />
                </button>
              </div>

              <div className="wb-inspector-body">
                {(activeCitation.citation.lesson || activeCitation.citation.lesson_title) && (
                  <h4>{activeCitation.citation.lesson || activeCitation.citation.lesson_title}</h4>
                )}
                {(activeCitation.citation.course || activeCitation.citation.location) && (
                  <p className="wb-muted-text">
                    {activeCitation.citation.location || activeCitation.citation.course}
                  </p>
                )}

                {(activeCitation.citation.image ||
                  activeCitation.citation.image_url ||
                  activeCitation.citation.ppt_url) && (
                  <button
                    type="button"
                    className="wb-inspector-slide-btn"
                    onClick={() =>
                      setLightboxSlide({
                        url:
                          activeCitation.citation.image ||
                          activeCitation.citation.image_url ||
                          activeCitation.citation.ppt_url ||
                          '',
                        title:
                          activeCitation.citation.lesson ||
                          activeCitation.citation.lesson_title ||
                          '引用课件截图',
                      })
                    }
                  >
                    <img
                      className="wb-inspector-slide-img"
                      src={
                        activeCitation.citation.image ||
                        activeCitation.citation.image_url ||
                        activeCitation.citation.ppt_url
                      }
                      alt="引用课件截图"
                    />
                  </button>
                )}

                {(activeCitation.citation.video || activeCitation.citation.ppt_video) && (
                  <div className="wb-inspector-video">
                    <video
                      key={`${activeCitation.citation.id}-${activeCitation.citation.start ?? 0}`}
                      ref={inspectorVideoRef}
                      src={activeCitation.citation.video || activeCitation.citation.ppt_video || undefined}
                      controls
                      playsInline
                      onLoadedMetadata={() => {
                        if (inspectorVideoRef.current && activeCitation.citation.start !== undefined) {
                          inspectorVideoRef.current.currentTime = activeCitation.citation.start
                        }
                      }}
                    />
                    {activeCitation.citation.start !== undefined && (
                      <button
                        type="button"
                        className="wb-btn wb-btn-secondary wb-btn-xs"
                        onClick={() => {
                          if (!inspectorVideoRef.current) return
                          inspectorVideoRef.current.currentTime = activeCitation.citation.start!
                          void inspectorVideoRef.current.play().catch(() => {})
                        }}
                      >
                        <Play size={12} aria-hidden="true" />
                        <span>从 {formatClock(activeCitation.citation.start)} 播放</span>
                      </button>
                    )}
                  </div>
                )}

                <blockquote className="wb-inspector-quote">
                  {activeCitation.citation.excerpt || activeCitation.citation.text || '（无摘录文本）'}
                </blockquote>

                {activeCitation.citation.lesson_id &&
                  (activeCitation.citation.course_id || currentScopeObj?.course_id) && (
                    <button
                      type="button"
                      className="wb-btn wb-btn-secondary wb-btn-full"
                      onClick={() =>
                        onNavigate(
                          courseHref(
                            activeCitation.citation.course_id || currentScopeObj!.course_id,
                            activeCitation.citation.lesson_id,
                            activeCitation.citation.start,
                          ),
                        )
                      }
                    >
                      <span>打开对应课次工作台</span>
                      <ArrowUpRight size={14} aria-hidden="true" />
                    </button>
                  )}
              </div>
            </div>
          </motion.aside>
        )}
      </AnimatePresence>

      {/* Conversation History Drawer */}
      <SlideOverDrawer
        open={historyOpen}
        onClose={() => setHistoryOpen(false)}
        title="对话历史"
        subtitle={`最近 ${historyGroups.length} 段问答记录`}
      >
        {historyGroups.length === 0 ? (
          <EmptyState compact icon={<History size={22} />} title="还没有历史对话" />
        ) : (
          <div className="wb-history-list">
            {historyGroups.map(group => (
              <button
                key={group.id}
                type="button"
                className={`wb-history-item ${group.id === conversationId ? 'is-active' : ''}`}
                onClick={() => loadHistoryConversation(group)}
              >
                <strong>{group.title}</strong>
                <span>
                  {group.scopeLabel}
                  {group.updatedAt ? ` · ${formatDateTime(group.updatedAt)}` : ''}
                </span>
              </button>
            ))}
          </div>
        )}
      </SlideOverDrawer>
      {/* Slide Lightbox */}
      <AnimatePresence>
        {lightboxSlide && (
          <>
            <motion.div
              className="wb-cmd-backdrop"
              initial={{opacity: 0}}
              animate={{opacity: 1}}
              exit={{opacity: 0}}
              onClick={() => setLightboxSlide(null)}
            />
            <motion.div
              role="dialog"
              aria-modal="true"
              aria-label={lightboxSlide.title}
              className="wb-slide-lightbox"
              initial={{opacity: 0, scale: 0.96}}
              animate={{opacity: 1, scale: 1}}
              exit={{opacity: 0, scale: 0.96}}
            >
              <div className="wb-slide-lightbox-bar">
                <span>{lightboxSlide.title}</span>
                <button
                  type="button"
                  className="wb-icon-btn"
                  onClick={() => setLightboxSlide(null)}
                  aria-label="关闭大图"
                >
                  <X size={16} />
                </button>
              </div>
              <img src={lightboxSlide.url} alt={lightboxSlide.title} />
            </motion.div>
          </>
        )}
      </AnimatePresence>
    </div>
  )
}
