// ═══ BUAA Learn Landing Page — Demo Interaction ═══

const content = document.querySelector('#demo-content')
const notesHTML = content.innerHTML
const tabs = document.querySelectorAll('.demo-tabs [role="tab"]')

const sources = [
  ['00:07:34', '分类、检测与分割', '分类回答图里是什么，检测还要指出它在哪里，分割则会标出每个像素属于哪个区域。'],
  ['00:12:56', '多模态如何理解图像', '图像和文字提供不同的信息。做图文检索时，模型把两者映射到同一个空间，让含义相近的图像和描述彼此靠近。'],
  ['00:14:15', '视觉 Transformer', '视觉 Transformer 先把图像切成小块，再用注意力机制判断哪些区域需要结合起来理解。'],
  ['00:21:30', '图文检索练习', '请选三组图文样本做检索。记录每组的匹配结果，再挑一个匹配错误，解释模型可能忽略了哪些信息。'],
]

let returnTarget

function show(view, source = 0) {
  for (const tab of tabs) {
    tab.setAttribute('aria-selected', String(tab.dataset.view === view))
  }

  if (view === 'notes') {
    content.innerHTML = notesHTML
  } else if (view === 'tasks') {
    content.innerHTML = `<div class="detail-view">
      <h3>图文检索练习</h3>
      <p>选取三组图文样本，对比检索结果，并解释一个匹配错误。</p>
      <button type="button" class="quote-button" data-source="3">查看原话 <span aria-hidden="true">↗</span></button>
    </div>`
  } else {
    const [time, title, quote] = sources[source]
    const backLabel = returnTarget?.view === 'tasks' ? '返回作业与事项' : '返回时间轴'
    content.innerHTML = `<div class="detail-view">
      <time>${time}</time>
      <h3>${title}</h3>
      <blockquote>${quote}</blockquote>
      <button type="button" class="quote-button" data-back>${backLabel}</button>
    </div>`
  }
}

// Tab switching
for (const tab of tabs) {
  tab.addEventListener('click', () => {
    returnTarget = undefined
    show(tab.dataset.view)
  })
}

// Source drill-down & back
content.addEventListener('click', event => {
  const source = event.target.closest('[data-source]')
  if (source) {
    const currentView = [...tabs].find(tab => tab.getAttribute('aria-selected') === 'true')?.dataset.view ?? 'notes'
    returnTarget = { view: currentView, index: source.dataset.source }
    show('source', Number(source.dataset.source))
    content.querySelector('[data-back]')?.focus({ preventScroll: true })
  } else if (event.target.closest('[data-back]')) {
    show(returnTarget?.view ?? 'notes')
    const target = returnTarget
      ? content.querySelector(`[data-source="${returnTarget.index}"]`)
      : tabs[0]
    target?.focus({ preventScroll: true })
  }
})

// ═══ Scroll Reveal ═══
const revealElements = document.querySelectorAll('.reveal')
if (!matchMedia('(prefers-reduced-motion: reduce)').matches && revealElements.length) {
  const observer = new IntersectionObserver(
    entries => {
      for (const entry of entries) {
        if (entry.isIntersecting) {
          entry.target.classList.add('visible')
          observer.unobserve(entry.target)
        }
      }
    },
    { threshold: 0.15 }
  )
  for (const el of revealElements) observer.observe(el)
}
