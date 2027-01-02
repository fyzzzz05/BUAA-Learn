export interface AppInfo {
  version: string
  runtime: 'tauri'
  platform: string
  arch: string
  can_open_data_dir: boolean
  can_pick_save_path?: boolean
  cli_available?: boolean
  cli_binary_path?: string | null
}

export interface AppUpdateDownloadState {
  status: 'idle' | 'downloading' | 'verifying' | 'ready' | 'error'
  version: string | null
  asset_name: string | null
  downloaded_bytes: number
  total_bytes: number | null
  progress: number | null
  error: string | null
  install_mode: 'installer' | 'auto_restart' | 'dmg' | 'browser'
}

export interface AppUpdate {
  current_version: string
  update_available: boolean
  latest_version: string | null
  release_url: string
  download_url: string | null
  asset_name: string | null
  size?: number | null
  sha256?: string | null
  install_mode?: 'installer' | 'auto_restart' | 'dmg' | 'browser'
  can_download_in_app?: boolean
  download_state?: AppUpdateDownloadState
  notes: string
}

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

export interface DirectLoginPrepareResponse {
  challenge_id: string
  captcha_required: boolean
  captcha_image?: string | null
  message?: string
}

export interface DirectLoginResponse {
  warning?: string | null
  status: 'ok' | 'captcha_required' | 'fallback_required' | 'error'
  challenge_id?: string
  captcha_image?: string | null
  error?: string
  auth?: AuthState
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
  target_label?: string
  course_id?: string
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
  start?: number
  source_quote?: string
  source_kind?: string
  source_clue_id?: string
  source_starts?: number[]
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
  source_starts?: number[]
  text: string
  lesson_id: string
  course_id: string
  course_name: string
  lesson_title: string
  evidence_ids?: string[]
}

export interface ModelConfig {
  local_provider?: string | null
  base_url: string
  model: string
  has_key: boolean
  ready: boolean
  assistant_models?: string[]
}

export type ModelTestStatus =
  | 'ok'
  | 'invalid_url'
  | 'invalid_model'
  | 'missing_key'
  | 'auth_error'
  | 'not_found'
  | 'rate_limited'
  | 'timeout'
  | 'unreachable'
  | 'http_error'
  | 'invalid_response'

export interface ModelTestResponse {
  ok: boolean
  status: ModelTestStatus
  message: string
  latency_ms: number
  http_status: number | null
}

export type ModelListStatus =
  | 'ok'
  | 'invalid_url'
  | 'missing_key'
  | 'auth_error'
  | 'unavailable'
  | 'rate_limited'
  | 'timeout'
  | 'unreachable'
  | 'http_error'

export interface ModelListResponse {
  ok: boolean
  status: ModelListStatus
  message: string
  models: string[]
  http_status: number | null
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
  ppt_video_url?: string
  videos?: {type?: string; url?: string; duration?: number}[]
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

export interface LessonClueStatus {
  state:
    | 'no_subtitles'
    | 'refining'
    | 'refine_failed'
    | 'all_ignored'
    | 'refined'
    | 'refined_empty'
    | 'unrefined'
    | 'rule_empty'
  model_ready: boolean
  raw_candidate_count: number
  ignored_count: number
  refined: boolean
  running: boolean
  error?: string | null
  refined_at?: string | null
}

export interface LessonDetailPayload {
  lesson: LessonSummary
  materials: LessonMaterials | null
  analysis: LessonAnalysis | null
  slides_pdf: SlidesPdfStatus | null
  clues?: ClueItem[] | null
  clue_status?: LessonClueStatus | null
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
  lesson?: string
  lesson_title?: string
  course?: string
  course_id?: string
  start?: number
  end?: number
  chapter?: number
  slide?: number
  screenshot_page?: number
  screenshot_time?: number
  nearby?: boolean
  filename?: string
  page?: number
  text?: string
  excerpt?: string
  image?: string | null
  image_url?: string
  ppt_video?: string | null
  ppt_url?: string
  video?: string | null
  location?: string
  corrected?: string | boolean
}

export interface AssistantQuote {
  evidence_id: string
  text: string
}

export interface AssistantAnswerSection {
  text: string
  evidence_ids?: string[]
  quotes?: (string | AssistantQuote)[]
}

export interface UIProseBlock {
  id: string
  type: 'prose'
  sections: AssistantAnswerSection[]
}

export interface UILessonOutlineItem {
  index: number
  title: string
  summary: string
  start?: number | null
  end?: number | null
  evidence_ids: string[]
  slide_image?: string | null
  slide_time?: number | null
  video_url?: string | null
}

export interface UILessonOutlineBlock {
  id: string
  type: 'lesson_outline'
  lesson_id: string
  course_id?: string
  title: string
  source_label?: string
  overview?: string
  keywords?: string[]
  duration?: number | null
  items: UILessonOutlineItem[]
}

export interface UISlideDeckItem {
  evidence_id: string
  lesson_id: string
  course_id?: string
  lesson_title?: string
  label: string
  start?: number | null
  end?: number | null
  image?: string | null
  caption?: string
  ocr_text?: string
  nearby?: boolean
  video_url?: string | null
}

export interface UISlideDeckBlock {
  id: string
  type: 'slide_deck'
  title: string
  compare_mode?: boolean
  items: UISlideDeckItem[]
}

export interface UITranscriptClipItem {
  evidence_id: string
  lesson_id: string
  course_id?: string
  lesson_title?: string
  start?: number | null
  end?: number | null
  text: string
  highlight?: string
  slide_image?: string | null
  video_url?: string | null
}

export interface UITranscriptClipBlock {
  id: string
  type: 'transcript_clip'
  title: string
  items: UITranscriptClipItem[]
}

export interface UICourseMapItem {
  lesson_id: string
  title: string
  date?: string
  summary: string
  keywords?: string[]
  evidence_ids: string[]
  start?: number | null
}

export interface UICourseMapBlock {
  id: string
  type: 'course_map'
  course_id?: string
  course: string
  indexed_count?: number
  unindexed_count?: number
  items: UICourseMapItem[]
}

export interface UIDeadlineItem {
  evidence_id: string
  kind: 'assignment' | 'notice'
  task_id?: string
  lesson_id?: string
  course_id?: string
  lesson_title?: string
  text: string
  deadline?: string
  done?: boolean
}

export interface UIDeadlineListBlock {
  id: string
  type: 'deadline_list'
  title: string
  items: UIDeadlineItem[]
}

export interface UIQuizItem {
  index: number
  question: string
  answer?: string
  evidence_ids?: string[]
  revealed?: boolean
}

export interface UIQuizCardBlock {
  id: string
  type: 'quiz_card'
  record_id: string
  hidden_on_server?: boolean
  items: UIQuizItem[]
}

export type AssistantUIBlock =
  | UIProseBlock
  | UILessonOutlineBlock
  | UISlideDeckBlock
  | UITranscriptClipBlock
  | UICourseMapBlock
  | UIDeadlineListBlock
  | UIQuizCardBlock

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
  elapsed_ms?: number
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
  ui_blocks?: AssistantUIBlock[]
  practice_answers_hidden?: boolean
  progress?: {
    status?: string
    phase?: string
    summary?: string
    steps?: AssistantProgressStep[]
    elapsed_ms?: number
    model_requests?: number
    review_requests?: number
  }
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
  progress?: {
    status?: string
    phase?: string
    summary?: string
    steps?: AssistantProgressStep[]
    elapsed_ms?: number
    model_requests?: number
    review_requests?: number
  }
  result?: AssistantTurn
  record?: AssistantTurn
}

export interface AssistantUsagePayload {
  model?: string
  context_model?: string | null
  context_window?: number | null
  context_tokens?: number | null
  context_used?: number | null
  input_tokens?: number
  output_tokens?: number
  prompt_tokens?: number
  completion_tokens?: number
  total_tokens?: number
  turns?: number
  requests?: number
  available?: boolean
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

export type PackPreset = 'light' | 'exam_review' | 'full' | 'custom'
export type PackFormat = 'zip' | 'markdown' | 'txt' | 'pdf'
export type PackExportMode = 'full' | 'new_lessons_only' | 'new_and_updated'

export interface BatchFetchLesson {
  lesson_id: string
  title: string
  date?: string
  status: 'ready' | 'partial' | 'no_recording' | 'failed' | 'pending' | 'fetching'
  has_transcript: boolean
  has_summary: boolean
  has_chapters: boolean
  has_slides: boolean
  message?: string
}

export interface BatchFetchState {
  course_id: string
  status: 'idle' | 'running' | 'completed' | 'partial' | 'failed'
  total: number
  completed: number
  partial: number
  no_recording: number
  failed: number
  pending: number
  error?: string | null
  updated_at?: string
  lessons: BatchFetchLesson[]
}

export interface CoursePackCustomConfig {
  lesson_ids: string[]
  include_summary: boolean
  include_chapters: boolean
  include_transcript: boolean
  include_clues: boolean
  include_slides_pdf: boolean
}

export interface CoursePackConfig {
  preset: PackPreset
  format: PackFormat
  max_volume_bytes: number
  custom: CoursePackCustomConfig
}

export interface CoursePackLastExport {
  exported_at: string
  preset: PackPreset
  format: PackFormat
  included_lessons: number
  artifact_id: string
  filename: string
  download_url: string
}

export interface CoursePackMissingItem {
  lesson_id: string
  title: string
  missing: string[]
}

export interface CoursePackLessonRow {
  lesson_id: string
  title: string
  date?: string
  status: 'new' | 'updated' | 'unchanged'
  has_transcript: boolean
  has_summary: boolean
  has_chapters: boolean
  has_slides: boolean
  missing: string[]
}

export interface CoursePackOverview {
  course_id: string
  course_name: string
  config: CoursePackConfig
  last_export: CoursePackLastExport | null
  summary: {
    total_lessons: number
    available_lessons: number
    new_lessons: number
    updated_lessons: number
    unchanged_lessons: number
    missing_items: CoursePackMissingItem[]
  }
  lessons: CoursePackLessonRow[]
  prompts_markdown: string
}

export interface CoursePackExportResult {
  empty_diff: boolean
  message?: string
  artifact_id: string | null
  filename: string | null
  download_url: string | null
  included_lessons: number
  volume_count: number
  prompts_markdown: string
  missing_items?: CoursePackMissingItem[]
}

export interface CoursePackRunState {
  run_id: string | null
  status: 'idle' | 'running' | 'completed' | 'failed'
  stage: 'idle' | 'sync_materials' | 'cache_slides' | 'packaging' | 'done' | 'error'
  label: string
  done: number
  total: number
  percent: number
  result: CoursePackExportResult | null
  error: string | null
}

// ── v0.4.1 Global FTS5 Search & Bookmarks (YUZ-16) ──────────────────────────
export type SearchMaterialType = 'transcript' | 'summary' | 'note'

export interface SearchNearbySlide {
  id: string
  start: number
  url: string
}

export interface SearchHit {
  id: string
  course_id: string
  course_name: string
  lesson_id: string
  lesson_title: string
  lesson_date: string
  material_type: SearchMaterialType
  start: number | null
  end: number | null
  text: string
  context_before: string
  context_after: string
  matched_terms: string[]
  has_recording: boolean
  has_slides: boolean
  nearby_slide: SearchNearbySlide | null
  bookmarked: boolean
}

export interface SearchUnfetchedCourse {
  course_id: string
  course_name: string
  total_lessons: number
  indexed_lessons: number
}

export interface SearchCoverage {
  total_courses: number
  indexed_courses: number
  total_lessons: number
  indexed_lessons: number
  unfetched_lessons: number
  unfetched_courses: SearchUnfetchedCourse[]
  indexed_segments: number
  indexed_summaries: number
  indexed_notes: number
}

export interface SearchFrequentItem {
  query: string
  count: number
}

export interface SearchResponse {
  query: string
  total: number
  hits: SearchHit[]
  coverage: SearchCoverage
  history: string[]
  frequent: SearchFrequentItem[]
}

export interface BookmarkItem {
  id: string
  course_id: string
  course_name: string
  lesson_id: string
  lesson_title: string
  lesson_date: string
  material_type: SearchMaterialType
  start: number | null
  end: number | null
  text: string
  context_before?: string
  context_after?: string
  nearby_slide?: SearchNearbySlide | null
  created_at?: string
}

// ── v0.4.1 Transcript Clues (YUZ-17 / YUZ-26) ──────────────────────────────
export type ClueKind = 'homework' | 'exam' | 'schedule'
export type ClueStatus = 'pending' | 'confirmed' | 'ignored'

export interface ClueOccurrence {
  start: number
  end: number
}

export interface ClueItem {
  id: string
  course_id: string
  course_name: string
  lesson_id: string
  lesson_title: string
  lesson_date: string
  kind: ClueKind
  kind_label: string
  title?: string | null
  refined?: boolean
  quote: string
  context_before: string
  context_after: string
  start: number
  end: number
  due_hint: string | null
  date_ambiguous: boolean
  updates_previous?: boolean
  mention_count: number
  occurrences: ClueOccurrence[]
  status: ClueStatus
  bookmarked: boolean
  task_id: string | null
  has_recording: boolean
}

export interface ClueCounts {
  pending: number
  confirmed: number
  ignored: number
  bookmarked: number
  by_kind: Record<ClueKind, number>
}

export interface ClueCoverage {
  total_lessons: number
  scanned_lessons: number
  unfetched_lessons: number
}

export interface ClueRefineMeta {
  model_ready: boolean
  refined_lessons: number
  unrefined_candidate_lessons: number
  running: boolean
}

export interface ClueRefineStatus {
  status: 'idle' | 'running' | 'completed' | 'failed'
  total: number
  processed: number
  refined_lessons: number
  skipped_cached: number
  failed_lessons: number
  error?: string | null
}

export interface CluesResponse {
  clues: ClueItem[]
  counts: ClueCounts
  coverage: ClueCoverage
  refinement?: ClueRefineMeta
}

// ── v0.4.2 Daily Assistant & Notifications (YUZ-18/19/20) ───────────────────
export interface TodayClassItem {
  course_id: string
  name: string
  time: string
  room?: string
  teachers?: string
  status: 'upcoming' | 'ongoing' | 'finished'
}

export interface NextClassItem {
  course_id: string
  name: string
  date: string
  time: string
  room?: string
  is_today: boolean
}

export interface RecentReplayItem {
  course_id: string
  course_name: string
  lesson_id: string
  title: string
  date: string
  has_materials: boolean
  has_summary: boolean
  brief?: string
  unread: boolean
  updated_at?: string
}

export interface ReadingProgressItem {
  course_id: string
  course_name?: string
  lesson_id: string
  lesson_title?: string
  position_seconds: number
  scroll_ratio?: number
  updated_at: string
}

export interface PackUpdateHint {
  course_id: string
  course_name: string
  new_lessons?: number
  updated_lessons?: number
  summary?: {
    new_lessons?: number
    updated_lessons?: number
  }
  href?: string
  last_exported_at?: string
}

export interface TodayResponse {
  date: string
  weekday: string | number
  is_free_day: boolean
  today_classes: TodayClassItem[]
  next_class: NextClassItem | null
  recent_replays: RecentReplayItem[]
  pending_clues: ClueItem[]
  upcoming_tasks: TaskItem[]
  continue_reading: ReadingProgressItem[]
  pack_updates: PackUpdateHint[]
  unread_notifications_count: number
  auth_warning: string | null
}

export interface NotificationCategories {
  daily_digest: boolean
  materials_ready: boolean
  important_clues: boolean
  confirmed_deadlines: boolean
  login_expired: boolean
}

export interface QuietHoursConfig {
  enabled: boolean
  start: string
  end: string
}

export interface DailyPreferences {
  enabled: boolean
  categories: NotificationCategories
  quiet_hours: QuietHoursConfig
  auto_sync_latest: boolean
  desktop_background_resident: boolean
  desktop_autostart: boolean
}

export interface NotificationItem {
  id: string
  category: keyof NotificationCategories | string
  title?: string
  body?: string
  message?: string
  href?: string
  read?: boolean
  unread?: boolean
  created_at?: string
  updated_at?: string
  coalesced_count?: number
  deliver_system?: boolean
}

export interface NotificationsResponse {
  notifications: NotificationItem[]
  unread_count: number
  preferences: DailyPreferences
}
