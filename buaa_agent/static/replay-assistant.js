import {mountCombobox} from '/combobox.js';
import {mountCourseSummaries} from '/lesson-timeline.js';

const escape = value => String(value ?? '').replace(/[&<>"']/g, character => (
  {'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[character]
));
const count = value => Number(value || 0).toLocaleString('zh-CN');
const compactTokens = new Intl.NumberFormat('en', {notation: 'compact', maximumFractionDigits: 1});
const attachmentExtensions = /\.(pdf|txt|md|csv)$/i;
const maxFiles = 4, maxFileBytes = 8 * 1024 * 1024;
const time = value => {
  const seconds = Math.floor(value);
  return [Math.floor(seconds / 3600), Math.floor(seconds / 60) % 60, seconds % 60]
    .map(part => String(part).padStart(2, '0')).join(':');
};
const rangeLabel = range => `${time(range.start)}–${time(range.end)}`;
const sameReplayRange = (left, right) => left?.start === right?.start && left?.end === right?.end;
const renderQuestionRange = range => range
  ? `<span class="replay-question-range">${escape(rangeLabel(range))}</span>` : '';
const sourceTypes = {courseware: '课件', diagram_ocr: '图表 OCR', transcript: '字幕',
  ppt_ocr: 'PPT 截图 OCR', platform_chapter: '智学北航段落总结', platform_summary: '智学北航内容摘要',
  platform_review: '智学北航重点回顾'};
const steps = {search: '搜索课程资料', slide: '读取课件', transcript: '读取字幕',
  outline: '读取整讲提纲', lesson_sections: '读取课堂分段', platform_chapters: '读取学校段落总结',
  attachment: '读取附件', lessons: '查询课次目录', ppt: '核对 PPT 截图',
  course_outline: '读取课程提纲', course_summaries: '读取各讲的学校摘要',
  evidence: '恢复引用原文', request_course_materials: '请求补充课程资料'};

function filePayload(file) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve({name: file.name, data: reader.result.split(',', 2)[1]});
    reader.onerror = () => reject(new Error(`无法读取附件「${file.name}」`));
    reader.readAsDataURL(file);
  });
}

function renderFiles(names = []) {
  return names.length ? `<ul class="replay-files replay-files-sent" aria-label="附件">
    ${names.map(name => `<li title="${escape(name)}">${escape(name)}</li>`).join('')}
  </ul>` : '';
}

function citationLabel(source) {
  if (source.type === 'attachment') {
    return source.filename + (source.page ? ' · 第 ' + source.page + ' 页' : '');
  }
  if (source.type === 'platform_summary') return sourceTypes[source.type] + ' · ' + source.lesson;
  const location = ['transcript', 'ppt_ocr', 'platform_chapter', 'platform_review'].includes(source.type)
    ? time(source.start) : '第 ' + source.slide + ' 页';
  const screenshot = source.screenshot_page ? ' · 截图第 ' + source.screenshot_page + ' 页' : '';
  return sourceTypes[source.type] + ' · ' + location + screenshot + (source.nearby ? ' · 相邻截图' : '');
}

function citationButton(record, source, compact = false) {
  const label = compact && source.type === 'transcript'
    ? time(source.start) + (source.screenshot_page ? ' · 第' + source.screenshot_page + '页' : '')
    : citationLabel(source);
  return `<button type="button" class="replay-citation" data-record="${escape(record.id)}"
    data-citation="${escape(source.id)}" title="${escape(citationLabel(source))}">${escape(label)}</button>`;
}

function outlineParts(text) {
  const content = text.replace(/^(?:[一二三四五六七八九十]+、|\d+[.)、])\s*/, '');
  const boundary = content.search(/[：:]/);
  return boundary > 0 && boundary <= 40
    ? [content.slice(0, boundary), content.slice(boundary + 1).trim()] : ['', content];
}

function sectionCitations(section, citations) {
  return [...new Set(section.evidence_ids)].map(id => citations[id]).filter(Boolean);
}

function showPptPreview(container, source) {
  const unavailable = () => {container.textContent = '暂无 PPT 预览';};
  function showFrame() {
    if (!source.ppt_video) return unavailable();
    const frame = document.createElement('video');
    frame.className = 'replay-source-image';
    frame.preload = 'metadata';
    frame.muted = true;
    frame.playsInline = true;
    frame.setAttribute('aria-label', '对应的课堂 PPT 画面');
    frame.addEventListener('loadedmetadata', () => {
      if (source.start < frame.duration) frame.currentTime = source.start;
      else unavailable();
    }, {once: true});
    frame.addEventListener('error', unavailable, {once: true});
    container.replaceChildren(frame);
    frame.src = source.ppt_video;
  }
  if (!source.image) return showFrame();
  const image = document.createElement('img');
  image.className = 'replay-source-image';
  image.alt = '对应的课堂 PPT 截图';
  image.addEventListener('error', showFrame, {once: true});
  container.replaceChildren(image);
  image.src = source.image;
}

function progressLabel(progress) {
  const status = {submitting: '正在发送', confirming: '正在确认发送', queued: '等待处理',
    cancelling: '正在停止', interrupted: '问答已中断', cancelled: '问答已停止'}[progress.status];
  if (status) return status;
  if (progress.status === 'running') {
    return {retrieval: '正在读取资料', answer: '模型处理中', review: '正在核对出处'}[progress.phase] || '问答进行中';
  }
  const label = {failed: '问答未完成', partial: '问答过程 · 部分完成'}[progress.status] || '问答过程';
  const duration = progress.elapsed_ms == null ? '' : ' · ' + elapsed(progress.elapsed_ms);
  return label + duration;
}

function progressRow(key, label, hint, fields = [], parameters) {
  const heading = `<span>${escape(label)}</span>${hint ? `<span class="replay-step-hint">${escape(hint)}</span>` : ''}`;
  return `<li data-progress-row="${key}">${fields.length ? `<details>
    <summary class="replay-step-heading">${heading}</summary>
    <div class="replay-step-detail">
      ${parameters ? `<div class="replay-step-parameters">
        <span>输入参数</span>
        <pre><code>${escape(JSON.stringify(parameters, null, 2))}</code></pre>
      </div>` : ''}
      <dl>${fields.map(([name, value]) => `<dt>${escape(name)}</dt><dd>${escape(value)}</dd>`).join('')}</dl>
    </div>
  </details>` : `<div class="replay-step-heading">${heading}</div>`}</li>`;
}

function progressRows(progress, lessonTitle) {
  const target = progress.target;
  const scope = target ? progressRow('scope', target.label,
    target.mode === 'lesson' ? '' : [`${count(target.indexed)} 讲已索引`,
      target.missing ? `${count(target.missing)} 讲缺资料` : ''].filter(Boolean).join(' · '),
  ) : '';
  const retrieval = progress.steps.map((step, index) => {
    const lessonCount = ['lessons', 'course_outline', 'course_summaries', 'request_course_materials'].includes(step.tool);
    const unit = lessonCount ? '讲' : ['lesson_sections', 'platform_chapters'].includes(step.tool) ? '段' : '条';
    const suffix = step.truncated ? '，本次仅读取部分结果' : '';
    const fields = [['结果', `${count(step.count)} ${unit}${suffix}`]];
    if (step.lesson_id) fields.push(['课次', lessonTitle(step.lesson_id)]);
    if (step.slide != null) {
      const chapter = step.chapter == null ? '' : `第 ${count(step.chapter)} 章 · `;
      fields.push(['课件', `${chapter}第 ${count(step.slide)} 页`]);
    }
    if (step.start != null || step.end != null) {
      const range = step.start == null ? `截至 ${time(step.end)}`
        : step.end == null ? `从 ${time(step.start)} 起`
          : step.end === step.start ? time(step.start) : `${time(step.start)}–${time(step.end)}`;
      fields.push(['回放时间', range]);
    }
    if (step.tool === 'course_outline' && step.count > 0 && step.total != null) {
      const start = step.offset ?? 0;
      const end = step.count > 1 ? '–' + count(start + step.count) : '';
      fields.push(['课次范围', `第 ${count(start + 1)}${end} / ${count(step.total)} 讲`]);
    }
    if (step.tool === 'course_summaries') {
      fields.push(...(step.lessons || []).map(lesson => [
        lesson.summary_missing ? '缺摘要' : '已读取', lesson.title,
      ]));
    }
    return progressRow(`step-${index}`, steps[step.tool] || '读取资料',
      step.elapsed_ms == null ? '' : elapsed(step.elapsed_ms), fields, step.parameters);
  }).join('');
  const reviewing = progress.status === 'running' && progress.phase === 'review';
  const review = progress.review_requests || reviewing ? progressRow('review', '核对出处',
    reviewing ? '进行中' : '', [['核对请求', `${count(progress.review_requests)} 次`]]) : '';
  const model = progress.model_requests
    ? progressRow('model', '模型请求', `${count(progress.model_requests)} 次`) : '';
  return scope + retrieval + review + model;
}

function renderProgress(progress, id, lessonTitle, live = false) {
  if (!live && !progress.steps.length && !progress.model_requests) return '';
  return `<details class="replay-steps" data-progress-id="${escape(id)}"${live ? ' data-live-progress open' : ''}>
    <summary><span data-progress-label>${escape(progressLabel(progress))}</span>
      <i class="replay-progress-dot" aria-hidden="true"></i></summary>
    <ol>${progressRows(progress, lessonTitle)}</ol>
  </details>`;
}

function updateProgressRows(list, nextRows) {
  const currentRows = new Map(Array.from(list.children, row => [row.dataset.progressRow, row]));
  let anchor = list.firstElementChild;
  for (const incoming of Array.from(nextRows.children)) {
    const key = incoming.dataset.progressRow;
    const row = currentRows.get(key) || incoming;
    if (row !== incoming) {
      const content = row.firstElementChild;
      const nextContent = incoming.firstElementChild;
      // Retain the disclosure and its summary so polling keeps focus and open state.
      if (content instanceof HTMLDetailsElement) {
        for (const [index, child] of Array.from(content.children).entries()) {
          const html = nextContent.children[index].innerHTML;
          if (child.innerHTML !== html) child.innerHTML = html;
        }
      } else if (content.innerHTML !== nextContent.innerHTML) {
        content.innerHTML = nextContent.innerHTML;
      }
    }
    if (row !== anchor) list.insertBefore(row, anchor);
    anchor = row.nextElementSibling;
    currentRows.delete(key);
  }
  for (const row of currentRows.values()) row.remove();
}

function updateProgress(current, next) {
  const label = current.querySelector('[data-progress-label]');
  const nextLabel = next.querySelector('[data-progress-label]').textContent;
  if (label.textContent !== nextLabel) label.textContent = nextLabel;
  current.toggleAttribute('data-live-progress', next.hasAttribute('data-live-progress'));
  updateProgressRows(current.querySelector('ol'), next.querySelector('ol'));
}

function materialCard(record) {
  const card = record.material_request;
  if (card.status === 'declined') return '<p class="muted">已跳过此次资料获取。</p>';
  const waiting = card.status === 'pending';
  const retry = ['failed', 'interrupted', 'needs_login'].includes(card.status);
  const lessons = card.lessons.map(item =>
    `<li>${escape(item.title)}<span>${escape(item.missing.join('、'))}</span></li>`).join('');
  return `<section class="replay-material-card" data-material-id="${escape(record.id)}" aria-label="课程资料请求">
    <strong>${waiting ? '获取缺少的课程资料？' : retry ? '资料获取或续答未完成' : '正在补充课程资料'}</strong>
    <p>${escape(card.course)} · ${count(card.lessons.length)} 讲</p>
    <ul tabindex="0" aria-label="待获取资料的课次">${lessons}</ul>
    ${waiting ? '<p>同意后将从课堂回放获取字幕和 PPT 截图，继续回答这个问题。</p>' : ''}
    ${card.message ? `<p role="status">${escape(card.message)}</p>` : ''}
    ${waiting || retry ? `<div><button type="button" data-material-choice="approve">${retry ? '重试' : '同意获取并继续'}</button>
      <button type="button" data-material-choice="decline">${retry ? '结束' : '暂不获取'}</button></div>` : ''}
  </section>`;
}

// Standalone assistant-ui Timeline adapted for the replay chat's DOM renderer.
// https://www.assistant-ui.com/elements/timeline
export function renderSectionTimeline(rows, label = '课堂分段') {
  return `<ol class="replay-section-timeline" data-slot="timeline" aria-label="${escape(label)}">
    ${rows.map(({timestamp, title, summary, sectionIndex, anchor}) => `
      <li${sectionIndex == null ? '' : ` data-answer-section="${escape(sectionIndex)}"`}
         ${anchor ? ` data-reader-anchor="${escape(anchor)}"` : ''}>
        ${timestamp}
        <span class="replay-section-rail" aria-hidden="true"></span>
        <div class="replay-section-content">
          ${title ? `<h3>${escape(title)}</h3>` : ''}
          <p>${escape(summary)}</p>
        </div>
      </li>`).join('')}
  </ol>`;
}

function renderLessonSections(record) {
  const rows = record.lesson_sections.map(part => {
    const section = record.answer.sections[part.section_index];
    const range = `${time(part.start)}–${time(part.end)}`;
    const sources = section ? sectionCitations(section, record.citations) : [];
    const source = sources.find(candidate => candidate.type === 'transcript') || sources[0];
    const timestamp = source
      ? `<button type="button" class="replay-section-time" data-record="${escape(record.id)}"
           data-citation="${escape(source.id)}" aria-label="${escape(range)}，查看出处">${escape(range)}</button>`
      : `<span class="replay-section-time">${escape(range)}</span>`;
    const titleEnd = section?.text.indexOf('\n') ?? -1;
    const title = titleEnd >= 0 ? section.text.slice(0, titleEnd) : '';
    const summary = section?.text.slice(titleEnd + 1) ?? '暂未核实该段内容。';
    return {timestamp, title, summary, sectionIndex: section ? part.section_index : null};
  });
  return renderSectionTimeline(rows);
}

function renderAnswer(record, lessonTitle, dockedMaterialId) {
  const {answer, citations} = record;
  const outline = !record.course_overview && record.steps.some(step => step.tool === 'outline');
  const details = renderProgress(record.progress || {steps: record.steps, status: 'completed'}, record.id, lessonTitle);
  const timeline = record.lesson_sections?.length ? renderLessonSections(record) : '';
  const summariesEmpty = record.summary_coverage?.read === 0;
  const needsSchoolLogin = record.summary_coverage?.login_required;
  const coverageNotice = summariesEmpty
    ? needsSchoolLogin ? '学校连接未就绪，登录后可重新获取智能摘要。' : '本次未获取到这门课的学校智能摘要。'
    : record.coverage_notice;
  const coverage = coverageNotice ? `<p class="muted">${escape(coverageNotice)}</p>` : '';
  const courseSummaries = !summariesEmpty && record.course_summaries?.length
    ? `<section class="replay-course-summaries" aria-label="智学北航逐讲摘要">
         <h3>逐讲摘要</h3><div data-course-summaries="${escape(record.id)}"></div>
       </section>` : '';
  const timelineIndices = new Set(record.lesson_sections?.map(part => part.section_index));
  const sections = answer.sections.map((section, index) => {
    if (timelineIndices.has(index)) return '';
    const sources = sectionCitations(section, citations);
    if (outline && sources.length && sources.every(source => source.type === 'transcript')) {
      const [title, description] = outlineParts(section.text);
      return `<div class="replay-outline-row" data-answer-section="${index}">
        <div>${citationButton(record, sources[0], true)}</div>
        <div>${title ? `<h3>${escape(title)}</h3>` : ''}
          <p class="replay-outline-description">${escape(description)}</p></div>
      </div>`;
    }
    return `<p data-answer-section="${index}"><span class="replay-answer-text">${escape(section.text)}</span> ${sources.map(source => citationButton(record, source)).join('')}</p>`;
  }).join('');
  return `<article class="replay-turn" data-turn-id="${escape(record.id)}">
    <div class="replay-user-message">${renderFiles(record.attachments)}
      ${renderQuestionRange(record.replay_range)}
      <p class="replay-question">${escape(record.question)}</p></div>
    ${record.material_request ? (record.id === dockedMaterialId ? '' : materialCard(record)) : `
    ${details}
    <div class="replay-answer">${record.course_overview ? '' : coverage}${timeline}${sections}
      ${courseSummaries}
      ${record.course_overview ? coverage : ''}
      ${answer.insufficient && (!summariesEmpty || answer.sections.length)
        ? `<p class="replay-answer-text">${escape(answer.insufficient)}</p>` : ''}
    </div>
    ${record.material_receipt?.length ? `<p class="muted">回放平台暂未提供完整资料：${escape(record.material_receipt.join('；'))}。</p>` : ''}
    <div class="replay-answer-actions">
      ${needsSchoolLogin ? '<button type="button" data-open-school-login>登录学校</button>' : ''}
      ${!summariesEmpty || answer.sections.length ? '<button type="button" data-copy-answer>复制</button>' : ''}
      <button type="button" data-retry-answer>重新回答</button>
    </div>`}
  </article>`;
}

const diagnosticStatuses = {running: '运行中', completed: '成功', partial: '部分结果', awaiting_approval: '等待批准', failed: '失败', interrupted: '已中断', cancelled: '已停止'};
const diagnosticStops = {repeated_tools: '重复查询，开始整理答案', deadline: '接近超时，开始整理答案',
  no_new_evidence: '检索暂未找到新出处，开始整理答案', request_budget: '达到检索预算，开始整理答案',
  timeout: '问答超时', connection_lost: '模型连接中断',
  provider_rate_limited: '模型服务暂时限流', provider_unavailable: '模型服务暂时不可用'};
const diagnosticTime = new Intl.DateTimeFormat('zh-CN', {
  month: 'numeric', day: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit',
  timeZone: 'Asia/Shanghai', hour12: false,
});
const elapsed = ms => ms >= 1000 ? (ms / 1000).toFixed(1) + ' 秒' : count(ms) + ' 毫秒';

function toolDetail(step) {
  const labels = [];
  if (step.lesson_id) labels.push('课次 ' + step.lesson_id);
  if (step.chapter != null) labels.push('第 ' + step.chapter + ' 章 · 第 ' + step.slide + ' 页');
  if (step.start != null) labels.push(time(step.start) + '–' + time(step.end));
  if (step.truncated) labels.push('结果已截取');
  return labels.join(' · ');
}

function diagnosticRow(run, open) {
  const label = diagnosticStatuses[run.status] || '未知状态';
  const date = new Date(run.started_at);
  const requestRows = run.requests.map((fragments, i) => {
    const request = run.model_requests[i];
    const status = request
      ? (request.http_status == null
        ? (run.status === 'running' ? '等待响应' : '未收到 HTTP 响应')
        : 'HTTP ' + request.http_status)
      : '';
    const latency = request?.elapsed_ms == null ? '' : ' · ' + elapsed(request.elapsed_ms);
    const tokens = request?.input_tokens == null || request?.output_tokens == null ? ''
      : ' · 输入 ' + count(request.input_tokens) + ' / 输出 ' + count(request.output_tokens) + ' tokens';
    const size = fragments.reduce((total, fragment) => total + fragment.characters, 0);
    const ids = fragments.map(fragment => fragment.id).join('、');
    return `<div class="replay-run-line">
      <div>模型请求 ${i + 1}${status ? ' · ' + escape(status) : ''}${escape(latency)}${escape(tokens)}
        ${ids ? `<span class="muted"> · ${escape(ids)}</span>` : ''}
      </div><span>${count(size)} 字符</span></div>`;
  }).join('');
  const toolRows = run.steps.map((step, index) => `<div class="replay-run-line">
      <span>${index + 1}. ${escape(steps[step.tool] || step.tool)}
        ${toolDetail(step) ? `<small class="muted"> · ${escape(toolDetail(step))}</small>` : ''}</span>
      <span>${count(step.count)} 条${step.elapsed_ms == null ? '' : ' · ' + elapsed(step.elapsed_ms)}</span>
    </div>`).join('');
  return `<details class="replay-run" data-run="${escape(run.id)}"${open ? ' open' : ''}>
    <summary>
      <span class="replay-run-title">${escape(run.scope)}</span>
      <span class="replay-run-status" data-status="${escape(run.status)}">${label}</span>
      <span class="replay-run-meta">
        ${Number.isNaN(date.getTime()) ? '' : escape(diagnosticTime.format(date))}
        ${run.elapsed_ms == null ? '' : ' · ' + escape(elapsed(run.elapsed_ms))}
        · ${count(run.requests.length)} 次请求 · ${count(run.characters)} 字符
      </span>
    </summary>
    <div class="replay-run-body">
      ${run.model ? `<p class="replay-run-model"><strong>${escape(run.model)}</strong>
        ${run.provider ? `<span class="muted"> · ${escape(run.provider)}</span>` : ''}</p>` : ''}
      ${run.history_turns ? `<p class="muted">续接 ${count(run.history_turns)} 轮对话</p>` : ''}
      ${run.error ? `<p class="replay-run-error">${escape(run.error)}${run.error_type
        ? ` <code>${escape(run.error_type)}</code>` : ''}</p>` : ''}
      ${diagnosticStops[run.stop_reason] ? `<p class="muted">${diagnosticStops[run.stop_reason]}</p>` : ''}
      ${toolRows ? `<section aria-label="工具步骤"><h3>工具步骤</h3>${toolRows}</section>` : ''}
      ${requestRows ? `<section aria-label="模型请求"><h3>模型请求</h3>${requestRows}</section>` : ''}
      <p class="replay-run-id muted"><code>${escape(run.id)}</code></p>
    </div>
  </details>`;
}

export function mountReplayDiagnostics(root, {api, owner}) {
  const abort = new AbortController();
  let previous, loading = false;
  root.innerHTML = `<p class="panel-body muted" role="status">${owner ? '正在读取记录…' : '暂无问答记录'}</p>`;
  if (!owner) return {unmount() {}};

  async function refresh() {
    if (loading) return;
    loading = true;
    try {
      const {runs} = await api('/assistant/diagnostics', {signal: abort.signal});
      if (abort.signal.aborted) return;
      const signature = JSON.stringify(runs);
      if (signature === previous) return;
      previous = signature;
      const open = new Set([...root.querySelectorAll('details[open]')].map(row => row.dataset.run));
      const focused = root.querySelector('summary:focus')?.parentElement.dataset.run;
      root.innerHTML = runs.map(run => diagnosticRow(run, open.has(run.id))).join('')
        || '<p class="panel-body muted">暂无问答记录</p>';
      if (focused) root.querySelector(`[data-run="${CSS.escape(focused)}"] summary`)?.focus();
    } catch (error) {
      if (!abort.signal.aborted) {
        previous = undefined;
        root.innerHTML = `<p class="panel-body muted" role="status">${escape(error.message)}</p>`;
      }
    } finally {
      loading = false;
    }
  }

  void refresh();
  const timer = setInterval(refresh, 3000);
  return {unmount() {abort.abort(); clearInterval(timer);}};
}

export function mountReplayAssistant(root, actions, {api, owner, scope, entryLesson, entryRange, clearEntryRange, modelReady}) {
  let records = [], savedRuns = [], scopes = [], courses = [], models = [], select, modelSelect;
  let current = '', legacyScope = '', selectedModel = '', draftFiles = [];
  let error = '', pending = null, usageVersion = 0, conversation = null;
  let runStream = null, runRetry = null;
  let failedAttempt = null;
  let materialDockMarkup = '';
  let currentSource, sectionSources = [], sourceTrigger, loading = true;
  let scopeRevision, refreshingScopes = false;
  let replayRange = entryRange || null;
  const abort = new AbortController();
  const summaryMounts = new Map();

  actions.hidden = !owner;
  actions.innerHTML = owner
    ? '<button type="button" id="replay-new">新对话</button><button type="button" id="replay-history-open">对话历史</button>'
    : '';
  root.innerHTML = `
    <div class="replay-layout">
      <section class="replay-chat" aria-label="课程问答">
        <div class="replay-scroll"><div class="replay-conversation" aria-live="polite"></div></div>
        <div class="replay-material-dock" aria-live="polite" hidden></div>
        <form class="replay-composer" hidden>
          <div class="replay-range-chip" hidden>
            <span></span><button type="button" aria-label="移除回放时段">×</button>
          </div>
          <ul class="replay-files" aria-label="待发送附件" hidden></ul>
          <textarea name="question" aria-label="课程问题" placeholder="向课程资料提问…" rows="2"
            maxlength="2000" required></textarea>
          <div class="replay-compose-footer">
            <span class="replay-error" role="alert" hidden></span>
            <button class="replay-add-file" type="button" aria-label="添加文件" title="添加文件">
              <img src="/icons/plus.svg" alt="" width="18" height="18">
            </button>
            <input type="file" multiple accept=".pdf,.txt,.md,.csv" hidden>
            <div class="replay-selectors"><div id="replay-scope"></div><div id="replay-model"></div></div>
            <button class="replay-send" type="submit" aria-label="发送" disabled>
              <img src="/icons/arrow-up.svg" alt="" width="18" height="18">
            </button>
            <button class="replay-send replay-stop" type="button" aria-label="停止问答" title="停止问答" hidden>
              <span aria-hidden="true"></span>
            </button>
          </div>
        </form>
        <div class="replay-usage" aria-label="对话用量" aria-live="polite" hidden>
          <span class="replay-usage-context"><i aria-hidden="true"></i><span></span></span>
          <span class="replay-usage-total"><span></span></span>
        </div>
      </section>
      <aside class="replay-source-panel" aria-labelledby="replay-source-title" hidden></aside>
    </div>
    <dialog class="replay-history" aria-labelledby="replay-history-title">
      <header><h2 id="replay-history-title">对话历史</h2><button value="close">关闭</button></header>
      <div class="replay-history-list"></div>
    </dialog>
    <dialog class="replay-school-login" aria-labelledby="replay-school-login-title"
      aria-describedby="replay-school-login-description">
      <section class="replay-school-login-card">
        <header>
          <h2 id="replay-school-login-title">登录学校</h2>
          <button type="button" class="replay-school-login-close" aria-label="关闭" data-dismiss-school-login>
            <img src="/icons/x.svg" alt="" width="16" height="16">
          </button>
        </header>
        <p id="replay-school-login-description">登录北航统一身份认证后，可以重试获取这门课的智能摘要。</p>
        <div class="replay-school-login-actions">
          <button type="button" data-dismiss-school-login autofocus>稍后</button>
          <button type="button" class="replay-school-login-primary" data-action="login">去登录</button>
        </div>
      </section>
    </dialog>`;
  const chat = root.querySelector('.replay-conversation');
  const materialDock = root.querySelector('.replay-material-dock');
  const scroll = root.querySelector('.replay-scroll');
  const panel = root.querySelector('.replay-source-panel');
  const composer = root.querySelector('form');
  const input = composer.elements.question;
  const rangeChip = composer.querySelector('.replay-range-chip');
  const clearRange = rangeChip.querySelector('button');
  const send = composer.querySelector('.replay-send');
  const stop = composer.querySelector('.replay-stop');
  const addFile = composer.querySelector('.replay-add-file');
  const fileInput = composer.querySelector('input[type=file]');
  const fileList = composer.querySelector('.replay-files');
  const errorMessage = composer.querySelector('.replay-error');
  const history = root.querySelector('.replay-history');
  const schoolLogin = root.querySelector('.replay-school-login');
  const historyList = history.querySelector('.replay-history-list');
  const usageStrip = root.querySelector('.replay-usage');
  const totalUsage = usageStrip.querySelector('.replay-usage-total');
  const contextUsage = usageStrip.querySelector('.replay-usage-context');
  const nativeDraftSizing = CSS.supports('field-sizing', 'content');

  function fitDraft() {
    if (nativeDraftSizing || composer.hidden) return;
    input.style.height = 'auto';
    input.style.height = input.scrollHeight + 'px';
  }

  if (!nativeDraftSizing) window.addEventListener('resize', fitDraft, {signal: abort.signal});

  function showUsage(usage) {
    const latest = usage?.context_tokens;
    const window = usage?.context_window
      || models.find(model => model.id === usage?.context_model)?.context_window;
    const ratio = latest != null && window ? latest / window : null;
    const percent = ratio == null ? '' : ratio > 0 && ratio < 0.01 ? '<1%' : Math.round(ratio * 100) + '%';
    const partial = usage?.available && usage.measured_requests < usage.requests;
    const total = usage?.available ? compactTokens.format(usage.total_tokens) + ' tok' + (partial ? '+' : '') : '—';
    totalUsage.lastElementChild.textContent = '本次对话 ' + total;
    totalUsage.title = usage?.available
      ? `当前对话累计：输入 ${count(usage.input_tokens)} + 输出 ${count(usage.output_tokens)} tokens${partial ? '（部分请求未报告用量）' : ''}`
      : '当前对话暂无服务商返回的 token 统计';
    contextUsage.lastElementChild.textContent = '上下文 ' + (
      percent || (latest == null ? '—' : compactTokens.format(latest) + ' tok')
    );
    contextUsage.title = latest == null ? '暂无模型请求的上下文用量'
      : `最近一次请求：${count(latest)}${window ? ' / ' + count(window) : ''} 输入 tokens${usage.context_model ? ' · ' + usage.context_model : ''}`;
    contextUsage.firstElementChild.style.setProperty('--context-used', Math.min(1, ratio ?? 0) * 100 + '%');
  }

  async function refreshUsage() {
    const version = ++usageVersion;
    const usageScope = conversation ? current : legacyScope || current;
    if (!usageScope) return showUsage(null);
    try {
      const query = new URLSearchParams({scope: usageScope});
      if (conversation) query.set('conversation', conversation);
      const usage = await api('/assistant/usage?' + query, {signal: abort.signal});
      if (version === usageVersion && !abort.signal.aborted) showUsage(usage);
    } catch {
      if (version === usageVersion && !abort.signal.aborted) showUsage(null);
    }
  }

  function lessonTitle(id) {
    return scopes.find(scope => scope.id === `lesson:${id}`)?.label || id;
  }

  function setReplayRange(range) {
    replayRange = range || null;
    if (entryRange && !sameReplayRange(entryRange, replayRange)) clearEntryRange?.();
  }

  function questionScope() {
    return replayRange ? `lesson:${entryLesson}` : current;
  }

  function conversationRecords() {
    return records.filter(record => conversation
      ? record.conversation === conversation
      : !record.conversation && record.scope === (legacyScope || current)).toReversed();
  }

  function dockedMaterial(entries) {
    return entries.findLast(record => record.material_request && record.material_request.status !== 'declined');
  }

  function renderMaterialDock(record) {
    const markup = record ? materialCard(record) : '';
    if (markup !== materialDockMarkup) {
      const sameRequest = materialDock.firstElementChild?.dataset.materialId === record?.id;
      const listTop = sameRequest ? materialDock.querySelector('ul')?.scrollTop || 0 : 0;
      const focusedChoice = materialDock.contains(document.activeElement) &&
        document.activeElement.matches(':focus-visible') && document.activeElement.dataset.materialChoice;
      const wasAtBottom = scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 32;
      materialDock.innerHTML = markup;
      materialDock.hidden = !markup;
      const list = materialDock.querySelector('ul');
      if (list) list.scrollTop = listTop;
      if (focusedChoice) {
        const next = materialDock.querySelector(`[data-material-choice="${focusedChoice}"]`);
        (next || input).focus({preventScroll: true});
      }
      materialDockMarkup = markup;
      if (wasAtBottom) scroll.scrollTop = scroll.scrollHeight;
    }
  }

  function mountSummaries(entries) {
    const rowsByTurn = new Map(entries.map(record => [record.id, record.course_summaries]));
    for (const node of chat.querySelectorAll('[data-course-summaries]')) {
      const id = node.dataset.courseSummaries;
      const rows = rowsByTurn.get(id);
      if (!rows) continue;
      const previous = summaryMounts.get(id);
      if (previous && previous.rows === rows) {
        if (node !== previous.node) node.replaceWith(previous.node);
        continue;
      }
      previous?.handle.unmount();
      summaryMounts.set(id, {node, rows, handle: mountCourseSummaries(node, rows)});
    }
    for (const [id, {node, handle}] of summaryMounts) {
      if (chat.contains(node)) continue;
      handle.unmount();
      summaryMounts.delete(id);
    }
  }

  function showConversation({preservePosition = false} = {}) {
    const available = courses.some(item => item.id === current)
      && (!replayRange || scopes.some(item => item.id === questionScope()));
    const entries = conversationRecords();
    const material = dockedMaterial(entries);
    composer.hidden = !owner || loading || !courses.length;
    rangeChip.hidden = !replayRange;
    if (replayRange) rangeChip.firstElementChild.textContent = `${lessonTitle(entryLesson)} · ${rangeLabel(replayRange)}`;
    clearRange.disabled = Boolean(pending);
    fitDraft();
    usageStrip.hidden = !available || !modelReady;
    input.disabled = Boolean(pending) || !available || !modelReady;
    addFile.disabled = input.disabled;
    send.disabled = input.disabled || !input.value.trim();
    send.hidden = Boolean(pending);
    stop.hidden = !pending;
    stop.disabled = !pending?.tracked || pending?.stopping;
    showDraftFiles();
    const newButton = actions.querySelector('#replay-new');
    if (newButton) newButton.disabled = loading || Boolean(pending);
    const empty = !owner ? '<h1>学习助手</h1><p>登录后查看本地课程，选择资料范围。</p>'
      : loading ? '<p>正在读取本地课程资料…</p>'
      : error ? `<h1>暂时无法读取资料</h1><p>${escape(error)}</p>`
      : !courses.length ? '<h1>暂无已索引课程</h1><p>导入回放资料后，即可在这里提问。</p>'
      : !available ? (replayRange ? '<h1>这节课暂无可用的回放索引</h1>' : '<h1>选择课程</h1>')
      : !modelReady ? '<h1>请先配置模型</h1><a class="button" href="#/settings">模型与设置</a>'
      : '<h1>想复习什么？</h1>';
    const attempt = pending || failedAttempt;
    const timeline = attempt && renderProgress(attempt.progress, attempt.id, lessonTitle, Boolean(pending));
    const previousProgress = new Map(Array.from(chat.querySelectorAll('[data-progress-id]'),
      timeline => [timeline.dataset.progressId, timeline]));
    const focused = document.activeElement;
    const summaryFocused = focused?.closest('[data-course-summaries]') && focused.matches(':focus-visible');
    const scrollTop = scroll.scrollTop;
    const wasAtBottom = scroll.scrollHeight - scrollTop - scroll.clientHeight < 32;
    chat.classList.toggle('replay-conversation-empty', !entries.length && !attempt);
    chat.innerHTML = entries.map(record => renderAnswer(record, lessonTitle, material?.id)).join('') + (attempt ? `
      <div class="replay-turn"><div class="replay-user-message">${renderFiles(attempt.names)}
        ${renderQuestionRange(attempt.replayRange)}
        <p class="replay-question">${escape(attempt.question)}</p></div>
        ${timeline || ''}
        ${!pending && (attempt.tracked || attempt.submission) ? `<div class="replay-answer-actions">
          ${attempt.error || !timeline ? `<span role="status">${escape(attempt.error || progressLabel(attempt.progress))}</span>` : ''}
          ${attempt.submission
            ? '<button type="button" data-retry-submission>重试发送</button>'
            : `<button type="button" data-resume-question${modelReady ? '' : ' disabled'}>继续问答</button>`}</div>` : ''}</div>`
      : (!entries.length || !available || !modelReady) ? empty : '');
    let restoredFocus = false;
    for (const next of chat.querySelectorAll('[data-progress-id]')) {
      const previous = previousProgress.get(next.dataset.progressId);
      if (!previous) continue;
      updateProgress(previous, next);
      next.replaceWith(previous);
      if (previous.contains(focused)) {
        focused.focus({preventScroll: true});
        restoredFocus = true;
      }
    }
    mountSummaries(entries);
    if (summaryFocused && chat.contains(focused)) {
      focused.focus({preventScroll: true});
      restoredFocus = true;
    }
    renderMaterialDock(material);
    scroll.scrollTop = restoredFocus || (preservePosition && !wasAtBottom) ? scrollTop : scroll.scrollHeight;
    return restoredFocus;
  }

  function newConversation() {
    if (pending) return;
    failedAttempt = null;
    conversation = crypto.randomUUID();
    legacyScope = '';
    clearSource();
    input.value = '';
    draftFiles = [];
    errorMessage.hidden = true;
    showConversation();
    showUsage(null);
    void refreshUsage();
    if (!input.disabled) input.focus({preventScroll: true});
  }

  function clearSource(restoreFocus = false) {
    currentSource = null;
    sectionSources = [];
    panel.hidden = true;
    panel.replaceChildren();
    if (restoreFocus && sourceTrigger?.isConnected) sourceTrigger.focus();
    sourceTrigger = null;
  }

  function showSource(source, focus = false) {
    currentSource = source;
    const groups = [
      {name: '课件', ids: sectionSources.filter(item => ['courseware', 'diagram_ocr'].includes(item.type))},
      {name: 'PPT 截图', ids: sectionSources.filter(item => item.type === 'ppt_ocr')},
      {name: '字幕', ids: sectionSources.filter(item => item.type === 'transcript')},
      {name: '智学北航智能摘要', ids: sectionSources.filter(item =>
        ['platform_chapter', 'platform_summary', 'platform_review'].includes(item.type))},
      {name: '附件', ids: sectionSources.filter(item => item.type === 'attachment')},
    ].filter(group => group.ids.length);
    const active = groups.find(group => group.ids.includes(source));
    panel.hidden = false;
    panel.innerHTML = `
      <header><h2 id="replay-source-title">出处</h2>
        <button type="button" data-source-close>关闭</button></header>
      ${groups.length > 1 ? `<div class="replay-source-tabs" role="group" aria-label="出处类型">
        ${groups.map(group => `<button type="button" data-source-id="${escape(group.ids[0].id)}"
          aria-pressed="${group === active}">${group.name}</button>`).join('')}
      </div>` : ''}
      ${active.ids.length > 1 ? `<div class="replay-source-options" role="group" aria-label="引用">
        ${active.ids.map(item => `<button type="button" data-source-id="${escape(item.id)}"
          aria-pressed="${item === source}">${escape(citationLabel(item))}</button>`).join('')}
      </div>` : ''}
      ${source.lesson ? `<div class="replay-source-location">${escape(source.lesson)}${source.chapter
        ? ' · 第 ' + escape(source.chapter) + ' 章' : ''}</div>` : ''}
      <h3>${escape(citationLabel(source))}</h3>
      ${source.image || source.ppt_video || source.screenshot_page ? '<div class="replay-source-ppt"></div>' : ''}
      <div class="replay-source-excerpt"><p>${escape(source.text)}</p>
        ${source.corrected ? `<p class="replay-corrected">校正后</p>
          <p>${escape(source.corrected)}</p>` : ''}
      </div>
      ${source.type === 'attachment' ? '' : source.video && Number.isFinite(source.start)
        ? `<button class="replay-play" type="button" data-source-play>
            从 ${time(source.start)} 播放原始回放</button>`
        : `<a class="button replay-lesson" href="#/course/${encodeURIComponent(source.course_id)}/lesson/${encodeURIComponent(source.lesson_id)}">打开课次</a>`}`;
    const preview = panel.querySelector('.replay-source-ppt');
    if (preview) showPptPreview(preview, source);
    if (focus) panel.querySelector('[data-source-close]').focus({preventScroll: true});
  }

  function courseForScope(id) {
    const item = scopes.find(candidate => candidate.id === id);
    return item ? `course:${item.course_id}` : '';
  }

  function pickCourse(value) {
    if (!value || value === current || pending) {
      select?.setValue(current);
      return;
    }
    entryLesson = null;
    setReplayRange(null);
    current = value;
    legacyScope = '';
    failedAttempt = null;
    errorMessage.hidden = true;
    clearSource();
    showConversation();
    showUsage(null);
    void refreshUsage();
  }

  function renderHistory() {
    const incomplete = savedRuns.filter(run => !run.result && !records.some(record => record.id === run.id));
    const runs = incomplete.map(run => `<button type="button" data-history-run="${escape(run.id)}"${pending ? ' disabled' : ''}>
      <strong>${escape(run.question)}</strong><span>${escape(progressLabel(makeAttempt(run).progress))}</span></button>`).join('');
    const answers = records.map(record => `<button type="button" data-history-id="${escape(record.id)}"${pending ? ' disabled' : ''}>
      <strong>${escape(record.question)}</strong><span>${escape(record.scope_label)}</span></button>`).join('');
    historyList.innerHTML = (runs + answers) || '<p>暂无问答记录</p>';
  }

  function showHistory() {
    renderHistory();
    history.showModal();
    void api('/assistant/runs', {signal: abort.signal}).then(({runs}) => {
      if (abort.signal.aborted || !history.open) return;
      if (JSON.stringify(runs.map(run => [run.id, run.status])) === JSON.stringify(savedRuns.map(run => [run.id, run.status]))) return;
      savedRuns = runs;
      renderHistory();
    }).catch(() => {});
  }

  function mountCourseSelect() {
    select?.unmount();
    select = courses.length ? mountCombobox(root.querySelector('#replay-scope'), {
      id: 'replay-scope-input', name: 'scope', label: '课程', placeholder: '选择课程',
      value: current, compact: true, resetSearchOnClose: true, popupSide: 'top',
      options: courses.map(item => ({value: item.id, label: item.course || item.label})),
      onChange: pickCourse,
    }) : null;
  }

  async function refreshScopes(revision) {
    if (!owner || scopeRevision === revision || pending || loading || refreshingScopes) return;
    if (root.querySelector('#replay-scope-input[aria-expanded="true"]')) return;
    refreshingScopes = true;
    try {
      const data = await api('/assistant', {signal: abort.signal});
      if (abort.signal.aborted || pending || root.querySelector('#replay-scope-input[aria-expanded="true"]')) return;
      const next = data.scopes.filter(item => item.id.startsWith('course:'));
      const previousOptions = courses.map(item => [item.id, item.course]);
      const optionsChanged = JSON.stringify(previousOptions) !== JSON.stringify(next.map(item => [item.id, item.course]));
      const previous = current;
      scopes = data.scopes;
      courses = next;
      if (!courses.some(item => item.id === current)) {
        current = (scope ? courseForScope(scope) : courses[0]?.id) || '';
      }
      scopeRevision = revision;
      if (error || optionsChanged || current !== previous) {
        error = '';
        showConversation();
        void refreshUsage();
      }
      if (optionsChanged || current !== previous) mountCourseSelect();
    } catch {
      // The next state poll retries a transient failure.
    } finally {
      refreshingScopes = false;
    }
  }

  async function load() {
    if (owner) {
      try {
        const [data, {runs}] = await Promise.all([
          api('/assistant', {signal: abort.signal}),
          api('/assistant/runs', {signal: abort.signal}).catch(() => ({runs: []})),
        ]);
        if (abort.signal.aborted) return;
        scopes = data.scopes;
        courses = scopes.filter(item => item.id.startsWith('course:'));
        models = data.models || [];
        records = data.history;
        savedRuns = runs;
        for (const run of runs.toReversed()) {
          if (run.result && !records.some(record => record.id === run.id)) records.unshift(run.result);
        }
        records = records.slice(0, 30);
        const recentCourse = courseForScope(records.find(record => courseForScope(record.scope))?.scope);
        const liveCourse = courseForScope(runs.find(run => activeRun(run.status))?.scope);
        current = scope ? courseForScope(scope) : liveCourse || recentCourse || courses[0]?.id || '';
        const matchesEntry = item => courseForScope(item.scope) === current
          && (!entryLesson || item.entry_lesson === entryLesson)
          && (!entryRange || sameReplayRange(item.replay_range, entryRange));
        const recent = records.find(item => entryRange ? matchesEntry(item) : courseForScope(item.scope) === current);
        const currentRuns = runs.filter(matchesEntry);
        const run = currentRuns.find(item => activeRun(item.status)) || currentRuns[0];
        const restored = run && !run.result ? run : null;
        conversation = restored ? restored.conversation
          : entryRange ? recent?.conversation || crypto.randomUUID()
          : entryLesson ? crypto.randomUUID() : recent?.conversation || null;
        legacyScope = conversation ? '' : restored?.scope || recent?.scope || '';
        if (restored) {
          const attempt = makeAttempt(restored);
          setReplayRange(restored.replay_range);
          if (activeRun(restored.status)) pending = attempt;
          else failedAttempt = attempt;
        }
        mountCourseSelect();
        selectedModel = models.find(model => model.id === restored?.model)?.id || models[0]?.id || '';
        if (models.length) modelSelect = mountCombobox(root.querySelector('#replay-model'), {
          id: 'replay-model-input', name: 'model', label: '模型', placeholder: '选择模型',
          value: selectedModel, compact: true, resetSearchOnClose: true, popupSide: 'top',
          options: models.map(item => ({value: item.id, label: item.id})),
          onChange(value) {
            if (pending || !value) return modelSelect.setValue(selectedModel);
            selectedModel = value;
          },
        });
        showUsage(null);
        void refreshUsage();
      } catch (failure) {
        error = failure.message;
      }
    }
    loading = false;
    if (!abort.signal.aborted) {
      showConversation();
      if (entryRange && !input.disabled) input.focus({preventScroll: true});
      watchRun();
    }
  }

  function useHistory(id) {
    if (pending) return;
    const saved = records.find(record => record.id === id);
    if (!saved) return;
    history.close();
    failedAttempt = null;
    conversation = saved.conversation || null;
    legacyScope = conversation ? '' : saved.scope;
    entryLesson = saved.entry_lesson || (saved.replay_range ? saved.scope.slice('lesson:'.length) : null);
    setReplayRange(saved.replay_range);
    current = courseForScope(saved.scope);
    select?.setValue(current);
    errorMessage.hidden = true;
    clearSource();
    showConversation();
    showUsage(null);
    void refreshUsage();
    const turn = chat.querySelector(`[data-turn-id="${CSS.escape(id)}"]`);
    turn?.scrollIntoView({block: 'nearest'});
  }

  function useRunHistory(id) {
    if (pending) return;
    const run = savedRuns.find(item => item.id === id);
    const course = run && courseForScope(run.scope);
    if (!course) return;
    history.close();
    current = course;
    conversation = run.conversation || null;
    legacyScope = conversation ? '' : run.scope;
    entryLesson = run.entry_lesson || (run.replay_range ? run.scope.slice('lesson:'.length) : null);
    setReplayRange(run.replay_range);
    if (activeRun(run.status)) pending = makeAttempt(run);
    failedAttempt = pending ? null : makeAttempt(run);
    select?.setValue(current);
    errorMessage.hidden = true;
    clearSource();
    showConversation();
    void refreshUsage();
    watchRun();
  }

  actions.querySelector('#replay-new')?.addEventListener('click', newConversation);
  actions.querySelector('#replay-history-open')?.addEventListener('click', showHistory);
  clearRange.addEventListener('click', () => {
    if (pending) return;
    setReplayRange(null);
    showConversation();
    if (!input.disabled) input.focus({preventScroll: true});
  });
  history.querySelector('header button').addEventListener('click', () => history.close());
  function openSchoolLogin(keyboard = false) {
    if (schoolLogin.open) return;
    schoolLogin.toggleAttribute('data-pointer', !keyboard);
    schoolLogin.showModal();
  }
  schoolLogin.addEventListener('pointerdown', () => schoolLogin.setAttribute('data-pointer', ''));
  schoolLogin.addEventListener('keydown', () => schoolLogin.removeAttribute('data-pointer'));
  schoolLogin.addEventListener('click', event => {
    if (event.target === schoolLogin || event.target.closest('[data-dismiss-school-login], [data-action="login"]')) {
      schoolLogin.close();
    }
  });
  historyList.addEventListener('click', event => {
    const run = event.target.closest('[data-history-run]');
    const record = event.target.closest('[data-history-id]');
    if (run) useRunHistory(run.dataset.historyRun);
    if (record) useHistory(record.dataset.historyId);
  });
  const materialUpdates = new Set();
  async function updateMaterial(id, choice) {
    if (materialUpdates.has(id)) return;
    materialUpdates.add(id);
    try {
      const options = {signal: abort.signal};
      if (choice) Object.assign(options, {method: 'POST', body: JSON.stringify({approve: choice === 'approve'})});
      const record = await api('/assistant/materials/' + id, options);
      const index = records.findIndex(row => row.id === id);
      if (abort.signal.aborted || index < 0 || JSON.stringify(records[index]) === JSON.stringify(record)) return;
      const previousDock = materialDock.firstElementChild?.dataset.materialId;
      records[index] = record;
      const material = dockedMaterial(conversationRecords());
      if (previousDock !== material?.id) {
        showConversation({preservePosition: true});
      } else if (id === material?.id) {
        renderMaterialDock(material);
      } else {
        const article = chat.querySelector(`[data-turn-id="${CSS.escape(id)}"]`);
        if (article) {
          article.outerHTML = renderAnswer(record, lessonTitle, material?.id);
          mountSummaries(conversationRecords());
        }
      }
      if (!record.material_request) void refreshUsage();
    } catch (failure) {
      if (choice && !abort.signal.aborted) showError(failure.message);
    } finally {
      materialUpdates.delete(id);
    }
  }
  const materialTimer = setInterval(() => {
    for (const record of records) {
      if (['fetching', 'running', 'queued'].includes(record.material_request?.status)
          && chat.querySelector(`[data-turn-id="${record.id}"]`)) void updateMaterial(record.id);
    }
  }, 1200);
  chat.addEventListener('pointerdown', event => {
    if (event.target.closest('.replay-steps summary, .replay-summary-trigger')) chat.setAttribute('data-progress-pointer', '');
  });
  document.addEventListener('keydown', () => chat.removeAttribute('data-progress-pointer'), {signal: abort.signal});
  function handleMaterialChoice(event) {
    const choice = event.target.closest('[data-material-choice]');
    if (!choice) return false;
    void updateMaterial(choice.closest('[data-material-id]').dataset.materialId, choice.dataset.materialChoice);
    return true;
  }
  materialDock.addEventListener('click', handleMaterialChoice);
  chat.addEventListener('click', event => {
    if (event.target.closest('[data-open-school-login]')) {
      openSchoolLogin(event.detail === 0);
      return;
    }
    if (handleMaterialChoice(event)) return;
    const command = event.target.closest('[data-copy-answer], [data-retry-answer]');
    if (command) {
      const record = records.find(row => row.id === command.closest('[data-turn-id]').dataset.turnId);
      if (!record) return;
      if (command.hasAttribute('data-retry-answer')) {
        if (!pending && modelReady) void askQuestion(record.question, record.scope, {previous: record});
      } else {
        const answer = [record.coverage_notice, ...record.answer.sections.map(section => section.text), record.answer.insufficient]
          .filter(Boolean).join('\n\n');
        void navigator.clipboard.writeText(answer).then(() => {
          command.textContent = '已复制';
        }, () => {command.textContent = '复制失败';});
      }
      return;
    }
    const button = event.target.closest('[data-citation]');
    if (!button) return;
    const record = records.find(row => row.id === button.dataset.record);
    const section = record?.answer.sections[button.closest('[data-answer-section]').dataset.answerSection];
    if (!section) return;
    const sources = sectionCitations(section, record.citations);
    const citation = sources.find(source => source.id === button.dataset.citation);
    if (citation) {
      sectionSources = sources;
      sourceTrigger = button;
      showSource(citation, true);
    }
  });
  panel.addEventListener('click', event => {
    if (event.target.closest('[data-source-close]')) clearSource(true);
    const switcher = event.target.closest('[data-source-id]');
    if (switcher) {
      const id = switcher.dataset.sourceId;
      const source = sectionSources.find(item => item.id === id);
      if (!source) return;
      const group = switcher.closest('.replay-source-options') ? '.replay-source-options' : '.replay-source-tabs';
      showSource(source);
      panel.querySelector(`${group} [data-source-id="${CSS.escape(id)}"]`)?.focus();
    }
    const play = event.target.closest('[data-source-play]');
    if (play && currentSource?.video) {
      const url = new URL(currentSource.video);
      if (url.origin !== 'https://resource.msa.buaa.edu.cn') return;
      url.hash = `t=${currentSource.start}`;
      const player = document.createElement('video');
      player.src = url.href;
      player.controls = true;
      player.playsInline = true;
      player.setAttribute('aria-label', '课堂原始回放');
      player.addEventListener('error', () => {
        const error = document.createElement('p');
        error.textContent = '暂时无法播放，请在课次详情打开原始回放。';
        player.replaceWith(error);
      }, {once: true});
      play.replaceWith(player);
      void player.play().catch(() => {});
    }
  });
  root.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !history.open && !panel.hidden) clearSource(true);
  });

  function showDraftFiles() {
    fileList.hidden = !draftFiles.length;
    fileList.innerHTML = draftFiles.map((file, index) => `<li>
      <span title="${escape(file.name)}">${escape(file.name)}</span>
      <button type="button" data-remove-file="${index}" aria-label="移除 ${escape(file.name)}"
        ${pending ? 'disabled' : ''}>×</button>
    </li>`).join('');
  }

  function showError(message) {
    errorMessage.textContent = message;
    errorMessage.hidden = !message;
  }

  addFile.addEventListener('click', () => fileInput.click());
  fileInput.addEventListener('change', () => {
    if (pending) return;
    let message = '';
    for (const file of fileInput.files) {
      if (!attachmentExtensions.test(file.name)) message = '附件支持 PDF、TXT、Markdown 和 CSV';
      else if (!file.size || file.size > maxFileBytes) message = `「${file.name}」为空或超过 8 MB`;
      else if (draftFiles.some(item => item.name === file.name && item.size === file.size
        && item.lastModified === file.lastModified)) continue;
      else if (draftFiles.length >= maxFiles) message = '每条消息最多添加 4 个文件';
      else draftFiles.push(file);
    }
    fileInput.value = '';
    showDraftFiles();
    showError(message);
  });
  fileList.addEventListener('click', event => {
    const button = event.target.closest('[data-remove-file]');
    if (!button || pending) return;
    const index = Number(button.dataset.removeFile);
    draftFiles.splice(index, 1);
    showDraftFiles();
    showError('');
    (fileList.querySelector(`[data-remove-file="${Math.min(index, draftFiles.length - 1)}"]`) || addFile).focus();
  });
  input.addEventListener('input', () => {
    fitDraft();
    send.disabled = input.disabled || !input.value.trim();
    errorMessage.hidden = true;
  });
  input.addEventListener('keydown', event => {
    if (event.key === 'Enter' && !event.shiftKey && !event.isComposing) {
      event.preventDefault();
      if (!send.disabled) composer.requestSubmit();
    }
  });
  composer.addEventListener('submit', event => {
    event.preventDefault();
    const question = input.value.trim();
    if (!question || send.disabled) return;
    void askQuestion(question, questionScope(), {files: draftFiles});
  });

  function activeRun(status) {
    return ['queued', 'running', 'cancelling'].includes(status);
  }

  function makeAttempt(run) {
    return {
      id: run.id, question: run.question, names: run.attachments,
      replayRange: run.replay_range,
      progress: run.progress || {steps: [], status: run.status, phase: 'retrieval'},
      tracked: true, stopping: run.status === 'cancelling', error: run.error,
    };
  }

  function applyRun(run) {
    if (abort.signal.aborted || pending?.id !== run.id) return;
    const attempt = pending;
    savedRuns = [run, ...savedRuns.filter(item => item.id !== run.id)].slice(0, 30);
    const stopping = attempt.stopping;
    Object.assign(attempt, makeAttempt(run));
    if (activeRun(run.status)) {
      attempt.stopping ||= stopping;
      stop.disabled = attempt.stopping;
      const timeline = chat.querySelector('[data-live-progress]');
      if (timeline) {
        const followProgress = !timeline.contains(document.activeElement)
          && scroll.scrollHeight - scroll.scrollTop - scroll.clientHeight < 32;
        const template = document.createElement('template');
        template.innerHTML = renderProgress(attempt.progress, attempt.id, lessonTitle, true);
        updateProgress(timeline, template.content.firstElementChild);
        if (followProgress) scroll.scrollTop = scroll.scrollHeight;
      }
      return;
    }
    clearRunWatch();
    pending = null;
    if (run.result) {
      records = [run.result, ...records.filter(record => record.id !== run.id)].slice(0, 30);
    } else {
      failedAttempt = attempt;
    }
    if (history.open) renderHistory();
    const progressFocused = showConversation({preservePosition: true});
    void refreshUsage();
    if (!history.open && !progressFocused) input.focus({preventScroll: true});
    if (!history.open && run.result?.summary_coverage?.login_required) openSchoolLogin();
  }

  function clearRunWatch() {
    runStream?.close();
    runStream = null;
    clearTimeout(runRetry);
    runRetry = null;
  }

  async function recoverRun(attempt) {
    try {
      const run = await api('/assistant/runs/' + attempt.id, {signal: abort.signal});
      if (pending === attempt) applyRun(run);
    } catch (failure) {
      if (!abort.signal.aborted && pending === attempt && [401, 404].includes(failure.status)) {
        applyRun({id: attempt.id, question: attempt.question, attachments: attempt.names, replay_range: attempt.replayRange,
          status: 'failed', error: failure.message});
      }
    }
    if (!abort.signal.aborted && pending === attempt) {
      runRetry = setTimeout(() => {
        runRetry = null;
        watchRun();
      }, 1500);
    }
  }

  function watchRun() {
    if (!pending?.tracked || runStream || runRetry !== null || abort.signal.aborted) return;
    const attempt = pending;
    const stream = new EventSource('/api/assistant/runs/' + attempt.id + '/events');
    runStream = stream;
    stream.onmessage = ({data}) => {
      if (runStream === stream) applyRun(JSON.parse(data));
    };
    stream.onerror = () => {
      if (runStream !== stream) return;
      clearRunWatch();
      void recoverRun(attempt);
    };
  }

  stop.addEventListener('click', async () => {
    if (!pending?.tracked || pending.stopping) return;
    const attempt = pending;
    stop.disabled = attempt.stopping = true;
    try {
      const run = await api('/assistant/runs/' + attempt.id + '/cancel', {method: 'POST', signal: abort.signal});
      applyRun(run);
    } catch (failure) {
      if (abort.signal.aborted || pending !== attempt) return;
      stop.disabled = attempt.stopping = false;
      showError(failure.message);
    }
  });

  chat.addEventListener('click', async event => {
    if (event.target.closest('[data-retry-submission]') && failedAttempt?.submission && !pending) {
      await submitPrepared(failedAttempt.submission, true);
      return;
    }
    if (!event.target.closest('[data-resume-question]') || !failedAttempt || pending || !modelReady) return;
    const attempt = failedAttempt;
    pending = {...attempt, tracked: false, progress: {...attempt.progress, status: 'queued'}};
    failedAttempt = null;
    errorMessage.hidden = true;
    showConversation();
    try {
      const run = await api('/assistant/runs/' + attempt.id + '/resume', {method: 'POST', signal: abort.signal});
      applyRun(run);
      watchRun();
    } catch (failure) {
      if (abort.signal.aborted) return;
      pending = null;
      failedAttempt = {...attempt, error: failure.message};
      showConversation({preservePosition: true});
    }
  });

  function matchesSubmission(submission, draft, files) {
    return submission.draft.question === draft.question && submission.draft.scope === draft.scope
      && submission.draft.model === draft.model && submission.draft.conversation === draft.conversation
      && submission.draft.entry_lesson === draft.entry_lesson && submission.draft.retry_of === draft.retry_of
      && sameReplayRange(submission.draft.replay_range, draft.replay_range)
      && submission.files.length === files.length && submission.files.every((file, index) => file === files[index]);
  }

  async function requestSubmission(submission, post) {
    const path = '/assistant/runs' + (post ? '' : '/' + submission.attempt.id);
    const signal = AbortSignal.any([abort.signal, AbortSignal.timeout(post ? 15000 : 4000)]);
    try {
      const run = await api(path, post ? {method: 'POST', signal, body: submission.body} : {signal});
      if (run.id !== submission.attempt.id || typeof run.status !== 'string') {
        throw Object.assign(new Error('无法确认问答是否已发送'), {status: 0});
      }
      return run;
    } catch (failure) {
      if (!post && failure.status === 404) return null;
      throw failure;
    }
  }

  async function confirmSubmission(submission, checkFirst) {
    if (checkFirst) {
      const existing = await requestSubmission(submission, false);
      if (existing) return existing;
    }
    const attempts = checkFirst ? 1 : 2;
    for (let index = 0; index < attempts; index++) {
      try {
        return await requestSubmission(submission, true);
      } catch (failure) {
        const status = failure.status;
        const ambiguous = status === 0 || status >= 500 || (status >= 200 && status < 300);
        if (abort.signal.aborted || !ambiguous) throw failure;
        submission.unconfirmed = true;
        pending.progress.status = 'confirming';
        const label = chat.querySelector('[data-live-progress] [data-progress-label]');
        if (label) label.textContent = progressLabel(pending.progress);
        const existing = await requestSubmission(submission, false);
        if (existing) return existing;
        if (index === attempts - 1) throw failure;
      }
    }
  }

  function showSubmissionFailure(failure, submission) {
    if (abort.signal.aborted) return;
    pending = null;
    if (submission?.unconfirmed) {
      failedAttempt = {...submission.attempt, submission, error: '发送结果未确认。'};
    } else {
      showError(failure.message);
    }
    showConversation({preservePosition: true});
    if (!input.disabled) input.focus({preventScroll: true});
  }

  async function submitPrepared(submission, checkFirst = false) {
    if (checkFirst) {
      pending = {...submission.attempt, progress: {...submission.attempt.progress, status: 'confirming'}};
      failedAttempt = null;
      errorMessage.hidden = true;
      showConversation();
    }
    try {
      const run = await confirmSubmission(submission, checkFirst);
      if (abort.signal.aborted) return;
      const {draft} = submission;
      const originalDraft = !draft.retry_of && matchesSubmission(submission, {
        ...draft, question: input.value.trim(), scope: questionScope(), model: selectedModel || null,
        conversation, entry_lesson: entryLesson, replay_range: replayRange || undefined,
      }, draftFiles);
      conversation = submission.conversation;
      if (originalDraft) {
        input.value = '';
        draftFiles = [];
        showDraftFiles();
      }
      applyRun(run);
      watchRun();
    } catch (failure) {
      showSubmissionFailure(failure, submission);
    }
  }

  async function askQuestion(question, askScope, {files = [], previous} = {}) {
    const range = previous ? previous.replay_range : replayRange;
    const draft = {scope: askScope, question, model: selectedModel || null,
      conversation, entry_lesson: previous ? previous.entry_lesson : entryLesson,
      replay_range: range || undefined, retry_of: previous?.id,
    };
    if (failedAttempt?.submission && matchesSubmission(failedAttempt.submission, draft, files)) {
      await submitPrepared(failedAttempt.submission, true);
      return;
    }
    const askConversation = !previous && !conversation && legacyScope && legacyScope !== askScope
      ? crypto.randomUUID() : conversation;
    const resume = askConversation !== conversation
      ? records.find(record => !record.conversation && record.scope === legacyScope) : undefined;
    const requestId = crypto.randomUUID().replaceAll('-', '');
    const attempt = {id: requestId, question, names: previous?.attachments || files.map(file => file.name),
      replayRange: range, progress: {steps: [], status: 'submitting', phase: 'retrieval'}};
    pending = attempt;
    failedAttempt = null;
    errorMessage.hidden = true;
    showConversation();
    try {
      const attachments = await Promise.all(files.map(filePayload));
      if (abort.signal.aborted) return;
      const body = JSON.stringify({...draft, conversation: askConversation, attachments, request_id: requestId,
        continue_from: resume?.id, reuse_attachments_from: previous?.attachment_set ? previous.id : undefined});
      await submitPrepared({attempt, body, draft, files: [...files], conversation: askConversation});
    } catch (failure) {
      showSubmissionFailure(failure);
    }
  }

  const usageTimer = setInterval(() => {if (pending) void refreshUsage();}, 2500);
  showConversation();
  void load();
  return {
    setIndexRevision(revision) {
      if (scopeRevision === undefined) scopeRevision = revision;
      else void refreshScopes(revision);
    },
    setModelReady(ready) {
      if (ready === modelReady) return;
      modelReady = ready;
      showConversation();
    },
    unmount() {
      abort.abort();
      clearInterval(materialTimer);
      clearRunWatch();
      clearInterval(usageTimer);
      select?.unmount();
      modelSelect?.unmount();
      for (const {handle} of summaryMounts.values()) handle.unmount();
      summaryMounts.clear();
      if (history.open) history.close();
      if (schoolLogin.open) schoolLogin.close();
      actions.hidden = true;
      actions.replaceChildren();
    },
  };
}
