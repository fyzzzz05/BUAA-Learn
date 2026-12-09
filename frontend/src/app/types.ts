export interface AuthProfile {
  owner?: string
  name?: string
}

export interface AuthState {
  state: 'offline' | 'waiting' | 'connected' | 'error'
  message: string
  logged_in: boolean
  profile: AuthProfile
  recording_authorized?: boolean
}

export interface SemesterMeta {
  id?: string
  synced_at?: string
}

export interface CourseItem {
  id: string
  name: string
  code?: string | null
  teachers?: string | null
  semester?: string
  recording_count?: number
  lessons_synced_at?: string | null
  synced_at?: string | null
}

export interface TimetableRow {
  course_id?: string | null
  name?: string | null
  date?: string | null
  time?: string | null
  room?: string | null
  teachers?: string | null
  start_time?: string | null
  end_time?: string | null
}

export interface TimetableData {
  semester?: string | null
  start?: string | null
  weeks?: number | null
  complete?: boolean
  rows: TimetableRow[]
}

export interface JobItem {
  id: string
  kind: string
  target?: string
  status: 'queued' | 'running' | 'completed' | 'failed' | 'interrupted'
  message?: string
  progress?: number | null
  stage?: string | null
  created_at?: string
  updated_at?: string
}

export interface AutomationRule {
  course_id: string
  enabled: boolean
  auto_analyze: boolean
  interval_minutes?: number
  next_run?: string
  pending_count?: number
  status?: string
}

export interface TaskItem {
  id: string
  course_id: string
  course_name: string
  lesson_id: string
  lesson_title: string
  text: string
  deadline?: string
  done: boolean
  superseded?: boolean
  evidence_ids?: string[]
}

export interface NoticeItem {
  text: string
  lesson_id: string
  course_id: string
  course_name: string
  lesson_title: string
  evidence_ids?: string[]
}

export interface ModelConfig {
  base_url: string
  model: string
  has_key: boolean
  ready: boolean
  assistant_models?: string[]
}

export interface AppStatePayload {
  auth: AuthState
  semester: SemesterMeta
  courses: CourseItem[]
  schedule: {rows: TimetableRow[]}
  timetable: TimetableData
  jobs: JobItem[]
  automations: AutomationRule[]
  tasks: TaskItem[]
  notices: NoticeItem[]
  model: ModelConfig
}

export interface LessonSummary {
  id: string
  course_id: string
  course_name?: string
  title: string
  date?: string
  teacher?: string
  duration?: number
  source_url?: string
  has_recording?: boolean
  has_materials?: boolean
  has_analysis?: boolean
  has_platform_summary?: boolean
  brief?: string
  keywords?: string[]
  materials_at?: string | null
  analysis_at?: string | null
}

export interface CourseDetailPayload {
  course: CourseItem
  lessons: LessonSummary[]
  automation: AutomationRule | null
}

export interface TranscriptSegment {
  id: string
  start: number
  end: number
  text: string
}

export interface SlideItem {
  id?: string
  index?: number
  time?: number
  start?: number
  url?: string
  image_url?: string
  path?: string
  caption?: string
}

export interface PlatformChapter {
  start: number
  end: number
  title: string
  summary: string
}

export interface PlatformSummary {
  overview?: string
  keywords?: string[]
  key_points?: string[]
  qa_pairs?: {question: string; answer: string}[]
}

export interface LessonMaterials {
  lesson_id?: string
  digest?: string
  segments?: TranscriptSegment[]
  slides?: SlideItem[]
  video_url?: string
  platform_chapters?: PlatformChapter[]
  platform_summary?: PlatformSummary
  missing?: string[]
}

export interface FindingItem {
  text: string
  deadline?: string
  evidence_ids?: string[]
}

export interface TimelineSection {
  kind: 'chapter' | 'unclassified' | 'gap'
  title: string
  summary: string
  start: number
  end: number
  start_id?: string
  end_id?: string
  knowledge_points?: FindingItem[]
  assignments?: FindingItem[]
  notices?: FindingItem[]
}

export interface LessonAnalysis {
  lesson_id: string
  course_id: string
  course_name: string
  lesson_title: string
  timeline_version?: number
  timeline_status?: 'complete' | 'partial'
  sections?: TimelineSection[]
  evidence?: Record<string, TranscriptSegment>
  assignments?: FindingItem[]
  notices?: FindingItem[]
}

export interface SlidesPdfStatus {
  slide_count: number
  created_at?: string
}

export interface LessonDetailPayload {
  lesson: LessonSummary
  materials: LessonMaterials | null
  analysis: LessonAnalysis | null
  slides_pdf: SlidesPdfStatus | null
}

export interface AssistantScopeLesson {
  id: string
  title: string
  duration?: number
  date?: string
}

export interface AssistantScope {
  id: string
  label: string
  course_id: string
  course: string
  lessons: AssistantScopeLesson[]
  fetchable?: {id: string; title: string; missing: string[]}[]
  unindexed_lessons?: number
}

export interface AssistantModelOption {
  id: string
  label?: string
}

export interface AssistantCitation {
  id: string
  type:
    | 'courseware'
    | 'diagram_ocr'
    | 'transcript'
    | 'ppt_ocr'
    | 'platform_chapter'
    | 'platform_summary'
    | 'lesson_note'
    | 'lesson_task'
    | 'attachment'
  lesson_id?: string
  lesson_title?: string
  course?: string
  start?: number
  end?: number
  slide?: number
  screenshot_page?: number
  nearby?: boolean
  filename?: string
  page?: number
  text?: string
  excerpt?: string
  image_url?: string
  ppt_url?: string
  location?: string
  corrected?: boolean
}

export interface AssistantAnswerSection {
  text: string
  evidence_ids?: string[]
  quotes?: string[]
}

export interface AssistantProgressStep {
  tool?: string
  label?: string
  count?: number
  hint?: string
  detail?: string
  query?: string
  lesson_id?: string
  start?: number
  end?: number
  status?: string
}

export interface AssistantMaterialRequest {
  status: 'pending' | 'fetching' | 'completed' | 'declined' | 'failed'
  course?: string
  course_id?: string
  job?: string
  message?: string
  lessons?: {id: string; title: string; missing?: string[]}[]
  unavailable?: string[]
}

export interface AssistantTurn {
  id: string
  conversation?: string
  scope: string
  scope_label?: string
  course?: string
  course_id?: string
  question: string
  created_at?: string
  model?: string
  attachments?: string[]
  replay_range?: {start: number; end: number}
  coverage_notice?: string
  source_summary?: string[]
  coverage_meta?: {indexed: number; unindexed: number}
  lesson_sections?: {part: number; start: number; end: number; section_index?: number}[]
  progress?: {status?: string; summary?: string; steps?: AssistantProgressStep[]}
  answer: {sections?: AssistantAnswerSection[]; insufficient?: string}
  citations: Record<string, AssistantCitation>
  material_request?: AssistantMaterialRequest
}

export interface AssistantContextPayload {
  scopes: AssistantScope[]
  history: AssistantTurn[]
  models: AssistantModelOption[]
}

export interface AssistantRunSnapshot {
  id: string
  status: 'queued' | 'running' | 'completed' | 'partial' | 'failed' | 'cancelled' | 'interrupted' | 'awaiting_approval'
  question?: string
  scope?: string
  conversation?: string
  model?: string
  error?: string
  progress?: {status?: string; summary?: string; steps?: AssistantProgressStep[]}
  record?: AssistantTurn
}

export interface AssistantUsagePayload {
  model?: string
  context_window?: number
  context_used?: number
  prompt_tokens?: number
  completion_tokens?: number
  total_tokens?: number
  requests?: number
}

export interface DiagnosticRun {
  id: string
  question?: string
  scope?: string
  model?: string
  status?: string
  error?: string
  started_at?: string
  duration_ms?: number
  requests?: number
  prompt_chars?: number
  steps?: AssistantProgressStep[]
}
