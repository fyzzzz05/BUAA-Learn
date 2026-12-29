import {useCallback, useEffect, useRef, useState} from 'react'
import {api} from '@/app/api'
import {useApp} from '@/app/store'
import type {CourseDetailPayload} from '@/app/types'
import {needsCatalogueRefresh} from './catalogue'

// The workspace is keyed by account and course, not by lesson.
export function useCourseCatalogue(courseId: string) {
  const {state, enqueueAction} = useApp()
  const [courseData, setCourseData] = useState<CourseDetailPayload | null>(null)
  const [error, setError] = useState('')
  const [syncError, setSyncError] = useState('')
  const [requesting, setRequesting] = useState(false)
  const [jobId, setJobId] = useState('')
  const [revision, setRevision] = useState(0)
  const attempted = useRef(false)
  const prevRecordingAuth = useRef(state?.auth.recording_authorized)
  const path = `/courses/${encodeURIComponent(courseId)}`
  const loggedIn = Boolean(state?.auth.logged_in)
  const recordingAuthorized = state?.auth.recording_authorized
  const reloadCourse = useCallback(() => setRevision(n => n + 1), [])

  useEffect(() => {
    if (prevRecordingAuth.current !== recordingAuthorized) {
      prevRecordingAuth.current = recordingAuthorized
      if (recordingAuthorized) {
        attempted.current = false
        setSyncError('')
      }
    }
  }, [recordingAuthorized])

  useEffect(() => {
    const controller = new AbortController()
    api<CourseDetailPayload>(path, {signal: controller.signal})
      .then(data => {
        if (!controller.signal.aborted) setCourseData(data)
      })
      .catch(err => {
        if (!controller.signal.aborted) setError(err instanceof Error ? err.message : '无法加载课程信息')
      })
    return () => controller.abort()
  }, [path, revision])

  const refreshCatalogue = useCallback(async () => {
    setSyncError('')
    setRequesting(true)
    let errMsg = ''
    const job = await enqueueAction(`${path}/sync`, undefined, {
      silent: true,
      onError: message => {
        errMsg = message
      },
    })
    if (job?.id) setJobId(job.id)
    else setSyncError(errMsg || '课次加载失败，请检查连接后重试')
    setRequesting(false)
  }, [path, enqueueAction])

  useEffect(() => {
    if (!loggedIn || !courseData || attempted.current) return
    attempted.current = true
    const running = state?.jobs.find(j => j.kind === 'course-sync' && j.target === courseId &&
      (j.status === 'queued' || j.status === 'running'))
    if (running) setJobId(running.id)
    else if (state?.auth.recording_authorized === false ||
      needsCatalogueRefresh(courseData.lessons, courseData.course.synced_at)) {
      void refreshCatalogue()
    }
  }, [loggedIn, courseData, courseId, state?.jobs, state?.auth.recording_authorized, refreshCatalogue])

  // A quick job can finish before the first poll. Track its ID even if we
  // never saw it running, and don't wait for unrelated background tasks.
  const job = state?.jobs.find(j => j.id === jobId)
  useEffect(() => {
    if (!jobId || job?.status === 'queued' || job?.status === 'running') return
    setJobId('')
    if (job?.status === 'failed' || job?.status === 'interrupted') {
      setSyncError(job.message || '课次加载失败')
    } else {
      reloadCourse()
    }
  }, [jobId, job, reloadCourse])

  return {courseData, error, syncError, refreshCatalogue, reloadCourse,
    loadingCourse: !courseData || requesting || Boolean(jobId) ||
      (loggedIn && !attempted.current && !courseData.lessons.length)}
}
