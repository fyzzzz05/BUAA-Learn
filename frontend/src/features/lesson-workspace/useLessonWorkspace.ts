import {useCallback, useEffect, useRef, useState} from 'react'
import {api} from '@/app/api'
import {lessonPath} from '@/app/learningApi'
import {courseHref} from '@/app/router'
import {useApp} from '@/app/store'
import type {LessonDetailPayload} from '@/app/types'
import {readStorage, writeStorage} from '@/shared/lib/format'
import {reconcileTrackedMaterialJobs} from './briefState'
import {useCourseCatalogue} from './useCourseCatalogue'

export function useLessonWorkspace(courseId: string, lessonId: string | undefined, onNavigate: (href: string) => void) {
  const {state, rememberCourse, enqueueAction, notify} = useApp()
  const {courseData, loadingCourse, error, syncError, refreshCatalogue, reloadCourse} = useCourseCatalogue(courseId)
  const [lessonData, setLessonData] = useState<LessonDetailPayload | null>(null)
  const [loadingLesson, setLoadingLesson] = useState(false)
  const [trackedJobs, setTrackedJobs] = useState<Record<string, string>>({})
  const [materialErrors, setMaterialErrors] = useState<Record<string, string>>({})
  const materialRequestGen = useRef<Record<string, number>>({})

  const materialError = lessonId ? (materialErrors[lessonId] ?? '') : ''

  const owner = state?.auth.profile?.owner || 'local'

  useEffect(() => {
    rememberCourse(courseId)
  }, [courseId, rememberCourse])

  useEffect(() => {
    if (lessonId || !courseData?.lessons.length) return
    const last = readStorage<string>(`buaa-last-lesson:${owner}:${courseId}`, '')
    const target = courseData.lessons.find(l => l.id === last)
      ?? courseData.lessons.find(l => l.has_recording)
      ?? courseData.lessons[0]
    onNavigate(courseHref(courseId, target.id))
  }, [courseData, courseId, lessonId, owner, onNavigate])

  const [lessonRevision, setLessonRevision] = useState(0)
  const reloadLesson = useCallback(() => {
    setLessonRevision(n => n + 1)
  }, [])
  const requestedLesson = useRef('')
  useEffect(() => {
    materialRequestGen.current = {}
    requestedLesson.current = ''
    setTrackedJobs({})
    setMaterialErrors({})
  }, [owner])
  useEffect(() => {
    setLessonData(prev => prev?.lesson.id === lessonId ? prev : null)
    if (!lessonId) return
    const controller = new AbortController()
    setLoadingLesson(true)
    api<LessonDetailPayload>(lessonPath(lessonId), {signal: controller.signal})
      .then(detail => {
        if (controller.signal.aborted) return
        setLessonData(detail)
        if (detail.materials) {
          setMaterialErrors(prev => {
            if (!(lessonId in prev)) return prev
            const next = {...prev}
            delete next[lessonId]
            return next
          })
        }
        writeStorage(`buaa-last-lesson:${owner}:${courseId}`, lessonId)
      })
      .catch(err => {
        if (!controller.signal.aborted) notify(err instanceof Error ? err.message : '无法加载课次详情', 'danger')
      })
      .finally(() => {
        if (!controller.signal.aborted) setLoadingLesson(false)
      })
    return () => controller.abort()
  }, [courseId, lessonId, owner, notify, lessonRevision])

  const fetchMaterials = useCallback(async (targetLessonId: string, toastMessage?: string) => {
    const gen = (materialRequestGen.current[targetLessonId] ?? 0) + 1
    materialRequestGen.current[targetLessonId] = gen
    setTrackedJobs(prev => {
      if (!(targetLessonId in prev)) return prev
      const next = {...prev}
      delete next[targetLessonId]
      return next
    })
    setMaterialErrors(prev => {
      if (!(targetLessonId in prev)) return prev
      const next = {...prev}
      delete next[targetLessonId]
      return next
    })
    const job = await enqueueAction(lessonPath(targetLessonId, 'materials'), toastMessage, {
      onError: message => {
        if (materialRequestGen.current[targetLessonId] === gen) {
          setMaterialErrors(prev => ({...prev, [targetLessonId]: message}))
        }
      },
    })
    if (materialRequestGen.current[targetLessonId] === gen && job?.id) {
      setTrackedJobs(prev => ({...prev, [targetLessonId]: job.id}))
    }
    return job
  }, [enqueueAction])

  // Direct links and the initially selected week take the same path as a click.
  const prevRecordingAuth = useRef(state?.auth.recording_authorized)
  useEffect(() => {
    const auth = state?.auth.recording_authorized
    if (prevRecordingAuth.current !== auth) {
      prevRecordingAuth.current = auth
      if (auth) {
        requestedLesson.current = ''
        setMaterialErrors({})
      }
    }
  }, [state?.auth.recording_authorized])
  useEffect(() => {
    const item = lessonData?.lesson
    if (!lessonData || !item || item.id !== lessonId || item.course_id !== courseId ||
        !state?.auth.logged_in ||
        !item.has_recording || item.has_materials || lessonData.materials) return
    if (requestedLesson.current === item.id) return
    const targetId = item.id
    const gen = (materialRequestGen.current[targetId] ?? 0) + 1
    materialRequestGen.current[targetId] = gen
    requestedLesson.current = targetId
    setTrackedJobs(prev => {
      if (!(targetId in prev)) return prev
      const next = {...prev}
      delete next[targetId]
      return next
    })
    setMaterialErrors(prev => {
      if (!(targetId in prev)) return prev
      const next = {...prev}
      delete next[targetId]
      return next
    })
    void enqueueAction(lessonPath(targetId, 'open'), undefined, {
      silent: true,
      onError: message => {
        if (materialRequestGen.current[targetId] === gen) {
          setMaterialErrors(prev => ({...prev, [targetId]: message}))
        }
      },
    }).then(job => {
      if (!job && requestedLesson.current === targetId) {
        requestedLesson.current = ''
      }
      if (materialRequestGen.current[targetId] !== gen) return
      if (job?.id) {
        setTrackedJobs(prev => ({...prev, [targetId]: job.id}))
      }
    })
  }, [lessonData, courseId, lessonId, state?.auth.logged_in, state?.auth.recording_authorized, enqueueAction])

  useEffect(() => {
    const next = reconcileTrackedMaterialJobs(trackedJobs, materialErrors, state?.jobs)
    if (!next.changed) return
    setTrackedJobs(next.trackedJobs)
    setMaterialErrors(next.materialErrors)
  }, [trackedJobs, materialErrors, state?.jobs])

  // Track this lesson independently: a newer course job can finish in the same poll.
  const completed = state?.jobs.find(j => j.status === 'completed' && j.target === lessonId)
  const lastCompleted = useRef(completed?.id)
  useEffect(() => {
    if (!completed || lastCompleted.current === completed.id) return
    lastCompleted.current = completed.id
    setLessonRevision(n => n + 1)
  }, [completed])

  const fetched = state?.jobs.find(j => j.status === 'completed' &&
    j.kind === 'materials' && courseData?.lessons.some(l => l.id === j.target))
  const lastFetched = useRef(fetched?.id)
  useEffect(() => {
    if (!fetched || lastFetched.current === fetched.id) return
    lastFetched.current = fetched.id
    reloadCourse()
  }, [fetched, reloadCourse])

  return {
    lessonData,
    loadingLesson,
    courseData,
    loadingCourse,
    error,
    syncError,
    materialError,
    refreshCatalogue,
    reloadLesson,
    fetchMaterials,
  }
}
