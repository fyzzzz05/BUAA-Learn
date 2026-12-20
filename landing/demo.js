// BUAA Learn Landing Page Interactive Demo & UI Controller

const TIMELINE_SEGMENTS = [
  {
    id: 'seg-0',
    start: '00:02:17',
    end: '00:06:10',
    percent: 16,
    title: '课程定位与在线实践平台',
    summary: '说明本课程以课堂讲授为主、结合在线平台完成实践练习；需提前注册账号并熟悉已开放的前三章示例。',
    tags: ['实践平台', '作业 1'],
    sourceMeta: '第 10 周周二 · 字幕片段 #014–#022',
    lines: [
      { time: '00:02:17', text: '这门课理论学时为主，没有单独排实验课，大家课后通过在线平台完成动手练习。' },
      { time: '00:03:04', text: '前三个章节的示例环境今天已经全部开放了，课间我会把入口链接发在群里。', highlight: true },
      { time: '00:04:18', text: '建议这周内先把环境跑通，后面三次作业都会在这个基础上展开。' },
    ],
  },
  {
    id: 'seg-1',
    start: '00:07:34',
    end: '00:12:40',
    percent: 42,
    title: '分类、检测与分割的任务边界',
    summary: '对比整图类别判断、目标边界框定位与像素级语义分割三类视觉任务，说明输出结构与损失设计的差异。',
    tags: ['图像分类', '目标检测', '语义分割'],
    sourceMeta: '第 10 周周二 · 字幕片段 #089–#104',
    lines: [
      { time: '00:07:34', text: '分类回答的是整张图里有什么，但很多工程场景光知道类别远远不够。' },
      { time: '00:09:12', text: '目标检测会进一步框出物体在哪里，而语义分割要明确到每一个像素属于哪一类。', highlight: true },
      { time: '00:11:05', text: '从分类到检测再到分割，本质上是空间定位粒度一步步变细的过程。' },
    ],
  },
  {
    id: 'seg-2',
    start: '00:12:56',
    end: '00:14:15',
    percent: 68,
    title: '多模态如何对齐图像与文本',
    summary: '借助图文对比学习，将图像特征与自然语言描述映射到共享语义空间，让语义相近的图文对彼此靠近。',
    tags: ['对比学习', '跨模态检索'],
    sourceMeta: '第 10 周周二 · 字幕片段 #152–#165',
    lines: [
      { time: '00:12:56', text: '为什么模型能听懂“画面左下角穿红衣服的骑行者”？关键在统一表征空间。' },
      { time: '00:13:22', text: '把图像编码和文本编码投射到同一个向量空间，配对样本拉近、不配对样本推远。', highlight: true },
      { time: '00:13:58', text: '这样一来，零样本分类和图文互相检索就可以用同一个相似度矩阵完成。' },
    ],
  },
  {
    id: 'seg-3',
    start: '00:14:15',
    end: '00:21:30',
    percent: 94,
    title: '视觉 Transformer 的分块与自注意力',
    summary: '将图像切分为固定大小 Patch 并附加位置编码，通过多头自注意力直接建立任意远距离图像块之间的依赖。',
    tags: ['ViT', 'Patch Embedding', '自注意力'],
    sourceMeta: '第 10 周周二 · 字幕片段 #166–#212',
    lines: [
      { time: '00:14:15', text: '卷积每次只看一个局部感受野，要堆很深才能让图像左上角和右下角产生联系。' },
      { time: '00:15:40', text: 'ViT 直接把图切成 16×16 的小块当成“词元”，加上位置编码后送进自注意力层。', highlight: true },
      { time: '00:17:08', text: '因此第一层就能建立全局关联，但代价是对数据规模和位置先验更敏感。' },
    ],
  },
];

const QA_DATA = {
  lesson: [
    {
      id: 'qa-vit',
      label: '老师怎么解释 ViT 的分块注意力？',
      question: '老师用什么思路解释视觉 Transformer 的分块注意力？它和卷积有什么区别？',
      trace: [
        '检索本讲字幕（2,045 条），命中时间段 00:14:15–00:18:20',
        '读取已索引课件 OCR，定位到第 18 页与第 19 页',
      ],
      paragraphs: [
        [
          { text: '老师先从卷积的局部感受野切入：CNN 需要逐层堆叠才能把远处区域的信息传递过来 ' },
          { cite: 'vit-sub-1' },
          { text: '。' },
        ],
        [
          { text: '为了解决全局建模问题，ViT 把整张图像切分为固定尺寸的 Patch（例如 16×16），线性投影后类比 NLP 中的“词元”，并拼上位置编码 ' },
          { cite: 'vit-slide-18' },
          { text: '，让自注意力在浅层就能直接计算任意两个图像块之间的相关性 ' },
          { cite: 'vit-sub-2' },
          { text: '。' },
        ],
      ],
      cites: {
        'vit-sub-1': {
          label: '字幕 14:15',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:14:15–00:14:52',
          title: '卷积的局部感受野局限',
          meta: '第 10 周周二 · 深度学习与智能视觉感知',
          lines: [
            { time: '00:14:15', text: '卷积每次只看一个局部感受野，要堆很深才能让图像左上角和右下角产生联系。', highlight: true },
            { time: '00:14:38', text: '当任务需要强全局上下文时，这种逐层扩散的效率就成了瓶颈。' },
          ],
        },
        'vit-slide-18': {
          label: '课件 P.18',
          kind: 'slide',
          badge: '课件出处',
          time: 'PPT 第 18 页 · 约 00:15:10',
          title: 'Vision Transformer (ViT) 输入构造',
          meta: '去重课件截图 · 第 18 / 42 页',
          bullets: [
            '图像划分：H×W×C → N 个固定大小的 16×16 图像块（Patch）',
            'Patch Embedding：展平后经线性映射得到固定维度向量',
            'Position Embedding：保留二维空间相对位置，防止自注意力丢失顺序',
          ],
        },
        'vit-sub-2': {
          label: '字幕 15:40',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:15:40–00:17:15',
          title: 'Patch 与全局自注意力对比',
          meta: '第 10 周周二 · 深度学习与智能视觉感知',
          lines: [
            { time: '00:15:40', text: 'ViT 直接把图切成 16×16 的小块当成“词元”，加上位置编码后送进自注意力层。', highlight: true },
            { time: '00:17:08', text: '因此第一层就能建立全局关联，但代价是对数据规模和位置先验更敏感。' },
          ],
        },
      },
    },
    {
      id: 'qa-exam',
      label: '期末考核方式和作业提交平台变了吗？',
      question: '这门课的期末考核方式是什么？平时作业提交在哪个平台？',
      trace: [
        '检索本讲字幕中的“考核 / 作业 / 平台”关键词，命中 00:21:30–00:24:10',
        '核对课程安排原话与课堂公告记录',
      ],
      paragraphs: [
        [
          { text: '考核方式已由去年的“考试”改为“考察”，期末以大作业形式提交，平时成绩（随堂考勤与提问）约占 10% ' },
          { cite: 'exam-sub-1' },
          { text: '。' },
        ],
        [
          { text: '作业发布与提交平台今年统一调整为 ASGrid 平台（非去年旧平台），后续会陆续布置三次作业并含一次生成式模型练习 ' },
          { cite: 'exam-sub-2' },
          { text: '。' },
        ],
      ],
      cites: {
        'exam-sub-1': {
          label: '字幕 22:08',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:22:08–00:22:46',
          title: '考核方式调整说明',
          meta: '第 10 周周二 · 深度学习与智能视觉感知',
          lines: [
            { time: '00:22:08', text: '今年考核方式从去年的考试改回考察，期末不用闭卷，按大作业提交评定。', highlight: true },
            { time: '00:22:32', text: '平时分大概占 10%，主要看平时随堂提问和出勤情况。' },
          ],
        },
        'exam-sub-2': {
          label: '字幕 21:30',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:21:30–00:22:02',
          title: 'ASGrid 作业平台与后续作业安排',
          meta: '第 10 周周二 · 深度学习与智能视觉感知',
          lines: [
            { time: '00:21:30', text: '那后面的话，我们会给大家布置一次生成式模型的作业，到时候可以稍微试一下。', highlight: true },
            { time: '00:21:49', text: '注意今年所有作业都在 ASGrid 平台发布和提交，不是去年那个平台，课间发邀请链接。' },
          ],
        },
      },
    },
  ],
  course: [
    {
      id: 'qa-cross-seg',
      label: '跨课次梳理：哪些讲提到过特征融合与多尺度？',
      question: '本学期已索引的课次里，哪几节课讲过“多尺度特征融合”，分别怎么展开的？',
      trace: [
        '跨 8 个已索引课次检索关键词：多尺度 / FPN / 感受野 / 跳跃连接',
        '聚合第 5 讲、第 8 讲与第 10 讲相关字幕与课件页',
      ],
      paragraphs: [
        [
          { text: '目前共有 3 讲系统讨论过这一主题：第 5 讲在卷积网络中通过残差与跳跃连接保留浅层高分辨率纹理 ' },
          { cite: 'cross-l5' },
          { text: '；' },
        ],
        [
          { text: '第 8 讲重点展开了特征金字塔（FPN），自顶向下把高层强语义传回低层以检测小目标 ' },
          { cite: 'cross-l8' },
          { text: '；第 10 讲则转向 ViT，用全局自注意力替代多尺度手工堆叠 ' },
          { cite: 'cross-l10' },
          { text: '。' },
        ],
      ],
      cites: {
        'cross-l5': {
          label: '第 5 讲 31:12',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 5 讲 · 00:31:12–00:32:05',
          title: '浅层细节与深层语义的互补',
          meta: '第 5 周周二 · 卷积网络与残差结构',
          lines: [
            { time: '00:31:12', text: '下采样越多语义越抽象，但边缘位置信息会丢，所以分割网络要用跳跃连接把浅层特征拼回来。', highlight: true },
          ],
        },
        'cross-l8': {
          label: '第 8 讲 P.24',
          kind: 'slide',
          badge: '跨课次课件',
          time: '第 8 讲 · PPT 第 24 页',
          title: 'Feature Pyramid Network (FPN) 结构',
          meta: '第 8 周周二 · 目标检测专题',
          bullets: [
            '自底向上路径：主干网络逐级提取多分辨率特征图',
            '自顶向下路径 + 横向连接：高层语义上采样与低层定位融合',
            '每层独立预测，显著提升小目标召回率',
          ],
        },
        'cross-l10': {
          label: '第 10 讲 15:40',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 10 讲 · 00:15:40–00:16:30',
          title: 'ViT 的全局依赖建模',
          meta: '第 10 周周二 · 图像理解与多模态',
          lines: [
            { time: '00:15:40', text: 'ViT 直接把图切成 16×16 的小块当成词元，不再靠金字塔逐级扩大感受野，第一层即可全局交互。', highlight: true },
          ],
        },
      },
    },
    {
      id: 'qa-cross-hw',
      label: '汇总这门课目前提过的所有作业与考核要求',
      question: '把前面几节课里老师提过的作业安排和最终成绩构成汇总给我。',
      trace: [
        '扫描本课程 8 讲已提取事项与对应课堂原文',
        '合并重复口头提醒，按截止顺序排序',
      ],
      paragraphs: [
        [
          { text: '课程共规划三次平时作业，依次覆盖线性分类、卷积网络图像处理（检测/分割方向）以及生成式模型实践 ' },
          { cite: 'hw-l10-1' },
          { text: '，全部通过 ASGrid 平台提交。' },
        ],
        [
          { text: '最终成绩由平时分（约 10%）与期末大作业考察构成，另包含结课专题汇报环节 ' },
          { cite: 'hw-l10-2' },
          { text: '。' },
        ],
      ],
      cites: {
        'hw-l10-1': {
          label: '第 10 讲 21:30',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 10 讲 · 00:21:30–00:22:00',
          title: '三次平时作业方向',
          meta: '第 10 周周二 · 课堂原话',
          lines: [
            { time: '00:21:30', text: '课程将陆续布置三次作业，涵盖分类、卷积网络图像处理以及一次生成式模型练习。', highlight: true },
          ],
        },
        'hw-l10-2': {
          label: '第 10 讲 22:08',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 10 讲 · 00:22:08–00:22:46',
          title: '考察方式与平时分占比',
          meta: '第 10 周周二 · 课堂原话',
          lines: [
            { time: '00:22:08', text: '本课程考核方式改为考察，期末以大作业形式完成，平时成绩约占 10%。', highlight: true },
          ],
        },
      },
    },
  ],
};

const TASKS_DATA = [
  {
    id: 'task-1',
    group: 'homework',
    title: '在在线实践平台完成账号注册，并跑通已开放的前三个实践章节',
    due: '本周日 23:59 前建议完成',
    course: '深度学习与智能视觉感知',
    done: false,
    time: '00:03:04–00:04:20',
    lines: [
      { time: '00:03:04', text: '前三个章节的示例环境今天已经全部开放了，课间我会把入口链接发在群里。', highlight: true },
      { time: '00:04:18', text: '大家课后自己注册账号练一遍，后面作业代码都会沿用这个环境。' },
    ],
  },
  {
    id: 'task-2',
    group: 'homework',
    title: '加入 ASGrid 课程作业平台（本学期作业统一发布与提交入口）',
    due: '下次课前完成加入',
    course: '深度学习与智能视觉感知',
    done: false,
    time: '00:21:45–00:22:04',
    lines: [
      { time: '00:21:45', text: '今年所有作业主要发布和提交在 ASGrid 平台，去年用的是别的平台，大家别登错了。', highlight: true },
      { time: '00:21:58', text: '课间会把邀请码发在微信群里，记得尽快加入。' },
    ],
  },
  {
    id: 'task-3',
    group: 'notice',
    title: '期末考核方式调整为「考察」（提交大作业，平时成绩约占 10%）',
    due: '重要考核提醒',
    course: '深度学习与智能视觉感知',
    done: false,
    time: '00:22:08–00:22:46',
    lines: [
      { time: '00:22:08', text: '本课程考核方式已由去年的考试改回考察，期末统一以大作业形式提交。', highlight: true },
      { time: '00:22:32', text: '平时分约占 10%，依据平时考勤和随堂提问情况评定。' },
    ],
  },
];

const SCREENSHOTS = {
  timetable: {
    src: 'images/hero-overview.png?v=spa-1',
    width: 1272,
    height: 909,
    title: '课程表总览',
    alt: 'BUAA Learn 课程表视图，按周显示已同步的多门课程卡片与今日高亮',
    caption: '按周同步学校课表，支持 ⌘K 快速跳转，点击课程即可打开详情并直达课次工作台。',
  },
  notes: {
    src: 'images/lesson-notes.png?v=spa-1',
    width: 1272,
    height: 909,
    title: '三栏分屏课堂时间轴',
    alt: 'BUAA Learn 全新三栏课次工作台：左侧课次目录、中间课堂时间轴笔记、右侧滑出的课堂原文核对面板',
    caption: '告别弹窗遮挡：左侧切课次、中间读时间轴、右侧同屏滑出课堂原话与回放定位。',
  },
  assistant: {
    src: 'images/lesson-assistant.png?v=spa-1',
    width: 1272,
    height: 909,
    title: '学习助手 · 带出处课程问答',
    alt: 'BUAA Learn 学习助手界面，包含检索过程折叠条、暖琥珀引用徽章与右侧出处核对抽屉',
    caption: '基于本地索引回答单讲或跨课次问题，点击任意琥珀色出处标签即在右侧核实原文。',
  },
  findings: {
    src: 'images/lesson-findings.png?v=spa-1',
    width: 1272,
    height: 909,
    title: '跨课程作业与事项',
    alt: 'BUAA Learn 跨课程作业与事项汇总清单，支持勾选完成与一键回课次核对原话',
    caption: '各门课提取出的作业、截止日期与重要考核提醒统一汇总，随时勾选并一键回课次核对。',
  },
  automations: {
    src: 'images/lesson-automations.png?v=spa-1',
    width: 1272,
    height: 909,
    title: '课程自动化整理',
    alt: 'BUAA Learn 课程自动化多课程勾选与自动生成笔记开关列表',
    caption: '按课程勾选自动获取与自动笔记，上课次日起定时检查新回放，草稿确认后统一保存生效。',
  },
};

function createEl(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

document.addEventListener('DOMContentLoaded', () => {
  initWorkbench();
  initGallery();
  initPlatformHint();
  initReveal();
});

function initWorkbench() {
  const tabs = Array.from(document.querySelectorAll('[data-wb-tab]'));
  const panels = {
    timeline: document.getElementById('panel-timeline'),
    qa: document.getElementById('panel-qa'),
    tasks: document.getElementById('panel-tasks'),
  };

  const inspBadge = document.getElementById('insp-badge');
  const inspTime = document.getElementById('insp-time');
  const inspBody = document.getElementById('insp-body');
  const inspHint = document.getElementById('insp-hint');

  const tlList = document.getElementById('tl-list');
  const tlMarkers = document.getElementById('tl-markers');
  const tlProgress = document.getElementById('tl-progress');
  const tlTrack = document.getElementById('tl-track');
  const tlClock = document.getElementById('tl-clock');
  const tlPlayBtn = document.getElementById('tl-play-btn');
  const tlPlayLabel = document.getElementById('tl-play-label');

  const scopeBtns = Array.from(document.querySelectorAll('[data-qa-scope]'));
  const qaPromptsEl = document.getElementById('qa-prompts');
  const qaThreadEl = document.getElementById('qa-thread');

  const tasksListEl = document.getElementById('wb-tasks-list');
  const todoCountEl = document.getElementById('wb-todo-count');
  const taskSummaryEl = document.getElementById('wb-task-summary');

  let activeTab = 'timeline';
  let activeSegIdx = 1;
  let playing = false;
  let playTimer = null;

  let qaScope = 'lesson';
  let qaIdx = 0;
  let activeCiteKey = null;

  let selectedTaskId = TASKS_DATA[0].id;
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function renderInspectorTranscript({ badge, time, title, meta, lines, replayTime }) {
    inspBadge.textContent = badge || '课堂原文';
    inspBadge.classList.remove('is-slide');
    inspTime.textContent = time;
    inspBody.replaceChildren();

    const h = createEl('h4', 'insp-title', title);
    const m = createEl('div', 'insp-source-meta', meta);
    const list = createEl('div', 'insp-transcript');

    lines.forEach((line) => {
      const row = createEl('div', line.highlight ? 'insp-line is-highlight' : 'insp-line');
      const t = createEl('time', '', line.time);
      const p = createEl('span', '', line.text);
      row.append(t, p);
      list.append(row);
    });

    inspBody.append(h, m, list);

    if (replayTime) {
      const bar = createEl('div', 'insp-replay-bar', `▶ 桌面端可从 ${replayTime} 直接播放原始回放`);
      inspBody.append(bar);
    }
  }

  function renderInspectorSlide({ badge, time, title, meta, bullets }) {
    inspBadge.textContent = badge || '课件出处';
    inspBadge.classList.add('is-slide');
    inspTime.textContent = time;
    inspBody.replaceChildren();

    const card = createEl('div', 'insp-slide-card');
    const head = createEl('div', 'insp-slide-header');
    head.append(createEl('span', '', meta), createEl('span', '', 'OCR 已索引'));
    const h = createEl('h4', '', title);
    const ul = createEl('ul');
    bullets.forEach((b) => ul.append(createEl('li', '', b)));
    card.append(head, h, ul);

    const bar = createEl('div', 'insp-replay-bar', '↗ 已绑定对应时间段回放与原版 PPT 截图');
    inspBody.append(card, bar);
  }

  // ── Timeline Rendering ──
  function renderTimeline() {
    const seg = TIMELINE_SEGMENTS[activeSegIdx];
    tlProgress.style.width = `${seg.percent}%`;
    tlClock.textContent = seg.start;

    tlMarkers.replaceChildren();
    TIMELINE_SEGMENTS.forEach((item, idx) => {
      const btn = createEl('button', idx === activeSegIdx ? 'tl-marker-btn is-active' : 'tl-marker-btn', item.start);
      btn.type = 'button';
      btn.setAttribute('aria-label', `跳到 ${item.start} ${item.title}`);
      btn.addEventListener('click', () => {
        stopPlayback();
        selectSegment(idx);
      });
      tlMarkers.append(btn);
    });

    tlList.replaceChildren();
    TIMELINE_SEGMENTS.forEach((item, idx) => {
      const li = createEl('li', idx === activeSegIdx ? 'tl-entry is-active' : 'tl-entry');
      li.tabIndex = 0;
      li.setAttribute('aria-current', idx === activeSegIdx ? 'true' : 'false');

      const top = createEl('div', 'tl-entry-top');
      top.append(createEl('span', 'tl-time-range', `${item.start}–${item.end}`));
      const srcBtn = createEl('button', 'tl-source-btn', '查看原文');
      srcBtn.type = 'button';
      srcBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        stopPlayback();
        selectSegment(idx);
      });
      top.append(srcBtn);

      const h4 = createEl('h4', '', item.title);
      const p = createEl('p', '', item.summary);
      const tags = createEl('div', 'tl-tags');
      item.tags.forEach((tag) => tags.append(createEl('span', 'tl-tag', tag)));

      li.append(top, h4, p, tags);
      li.addEventListener('click', () => {
        stopPlayback();
        selectSegment(idx);
      });
      li.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          stopPlayback();
          selectSegment(idx);
        }
      });
      tlList.append(li);
    });

    if (activeTab === 'timeline') {
      renderInspectorTranscript({
        badge: '课堂原文',
        time: `${seg.start}–${seg.end}`,
        title: seg.title,
        meta: seg.sourceMeta,
        lines: seg.lines,
        replayTime: seg.start,
      });
      inspHint.textContent = '点选任意时间段或点击「演播」体验按讲授顺序回看';
    }
  }

  function selectSegment(idx) {
    activeSegIdx = idx;
    renderTimeline();
  }

  function stopPlayback() {
    playing = false;
    if (playTimer) {
      clearInterval(playTimer);
      playTimer = null;
    }
    tlPlayBtn.setAttribute('aria-pressed', 'false');
    tlPlayLabel.textContent = '演播';
  }

  tlPlayBtn.addEventListener('click', () => {
    if (playing) {
      stopPlayback();
      return;
    }
    playing = true;
    tlPlayBtn.setAttribute('aria-pressed', 'true');
    tlPlayLabel.textContent = '暂停';
    const interval = reducedMotion ? 4200 : 2800;
    playTimer = setInterval(() => {
      activeSegIdx = (activeSegIdx + 1) % TIMELINE_SEGMENTS.length;
      renderTimeline();
    }, interval);
  });

  tlTrack.addEventListener('click', (e) => {
    const rect = tlTrack.getBoundingClientRect();
    const ratio = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const idx = Math.min(TIMELINE_SEGMENTS.length - 1, Math.floor(ratio * TIMELINE_SEGMENTS.length));
    stopPlayback();
    selectSegment(idx);
  });

  document.addEventListener('visibilitychange', () => {
    if (document.hidden && playing) stopPlayback();
  });

  // ── Course Q&A Rendering ──
  function renderQA() {
    const items = QA_DATA[qaScope];
    const current = items[qaIdx] || items[0];
    const citeKeys = Object.keys(current.cites);
    if (!activeCiteKey || !current.cites[activeCiteKey]) {
      activeCiteKey = citeKeys[0];
    }

    qaPromptsEl.replaceChildren();
    items.forEach((item, idx) => {
      const btn = createEl('button', idx === qaIdx ? 'qa-prompt-chip is-active' : 'qa-prompt-chip', item.label);
      btn.type = 'button';
      btn.addEventListener('click', () => {
        qaIdx = idx;
        activeCiteKey = Object.keys(item.cites)[0];
        renderQA();
      });
      qaPromptsEl.append(btn);
    });

    qaThreadEl.replaceChildren();
    qaThreadEl.append(createEl('div', 'qa-user-bubble', current.question));

    const details = createEl('details', 'qa-trace');
    const summary = createEl('summary', '', `检索过程 · 已核对 ${citeKeys.length} 处来源（展开查看）`);
    const ul = createEl('ul');
    current.trace.forEach((step) => ul.append(createEl('li', '', step)));
    details.append(summary, ul);
    qaThreadEl.append(details);

    const card = createEl('div', 'qa-answer-card');
    current.paragraphs.forEach((parts) => {
      const p = createEl('p');
      parts.forEach((part) => {
        if (part.text) {
          p.append(document.createTextNode(part.text));
        } else if (part.cite) {
          const citeObj = current.cites[part.cite];
          const btn = createEl(
            'button',
            part.cite === activeCiteKey ? 'cite-btn is-active' : 'cite-btn',
            citeObj.label,
          );
          btn.type = 'button';
          btn.setAttribute('aria-label', `核对出处 ${citeObj.label}`);
          btn.addEventListener('click', () => {
            activeCiteKey = part.cite;
            renderQA();
          });
          p.append(btn);
        }
      });
      card.append(p);
    });

    const note = createEl('div', 'qa-answer-note', '点击上方任意琥珀色出处标签，可在右侧即时核对原始字幕或课件页。');
    card.append(note);
    qaThreadEl.append(card);

    if (activeTab === 'qa') {
      const cite = current.cites[activeCiteKey];
      if (cite.kind === 'slide') {
        renderInspectorSlide(cite);
      } else {
        renderInspectorTranscript({
          badge: cite.badge,
          time: cite.time,
          title: cite.title,
          meta: cite.meta,
          lines: cite.lines,
          replayTime: cite.lines[0]?.time,
        });
      }
      inspHint.textContent = '回答中的每一条引用都可回溯至本地字幕或课件截图';
    }
  }

  scopeBtns.forEach((btn) => {
    btn.addEventListener('click', () => {
      qaScope = btn.dataset.qaScope;
      qaIdx = 0;
      activeCiteKey = null;
      scopeBtns.forEach((b) => b.classList.toggle('is-active', b === btn));
      renderQA();
    });
  });

  // ── Tasks Rendering ──
  function renderTasks() {
    const remaining = TASKS_DATA.filter((t) => !t.done).length;
    todoCountEl.textContent = String(remaining);
    taskSummaryEl.textContent = remaining > 0 ? `待完成 ${remaining} 项` : '本节事项已全部完成';

    tasksListEl.replaceChildren();
    const groups = [
      { key: 'homework', label: '课后作业' },
      { key: 'notice', label: '重要事项与考核提示' },
    ];

    groups.forEach((g) => {
      const wrapper = createEl('div');
      wrapper.append(createEl('h4', 'task-group-title', g.label));
      const list = createEl('div', 'task-list');

      TASKS_DATA.filter((item) => item.group === g.key).forEach((task) => {
        const classes = ['task-item'];
        if (task.done) classes.push('is-done');
        if (task.id === selectedTaskId) classes.push('is-selected');
        const row = createEl('div', classes.join(' '));

        const checkbox = createEl('input', 'task-checkbox');
        checkbox.type = 'checkbox';
        checkbox.checked = task.done;
        checkbox.setAttribute('aria-label', `标记已完成：${task.title}`);
        checkbox.addEventListener('change', () => {
          task.done = checkbox.checked;
          renderTasks();
        });

        const content = createEl('div', 'task-content');
        content.append(createEl('span', 'task-title', task.title));
        const meta = createEl('div', 'task-meta');
        meta.append(createEl('span', 'task-due', task.due), createEl('span', '', task.time));
        content.append(meta);

        const quoteBtn = createEl('button', 'task-quote-btn', '核对原话');
        quoteBtn.type = 'button';
        quoteBtn.addEventListener('click', () => {
          selectedTaskId = task.id;
          renderTasks();
        });

        row.append(checkbox, content, quoteBtn);
        list.append(row);
      });

      wrapper.append(list);
      tasksListEl.append(wrapper);
    });

    if (activeTab === 'tasks') {
      const currentTask = TASKS_DATA.find((t) => t.id === selectedTaskId) || TASKS_DATA[0];
      renderInspectorTranscript({
        badge: '布置原话',
        time: currentTask.time,
        title: currentTask.title,
        meta: `${currentTask.course} · 自动提取依据`,
        lines: currentTask.lines,
        replayTime: currentTask.lines[0]?.time,
      });
      inspHint.textContent = '勾选复选框可更新待办状态，点「核对原话」确认老师具体要求';
    }
  }

  // ── Tab Switching with Keyboard Support ──
  function switchTab(nextTab) {
    activeTab = nextTab;
    if (nextTab !== 'timeline') stopPlayback();

    tabs.forEach((tab) => {
      const isSelected = tab.dataset.wbTab === nextTab;
      tab.setAttribute('aria-selected', String(isSelected));
      tab.tabIndex = isSelected ? 0 : -1;
    });

    Object.entries(panels).forEach(([key, panel]) => {
      panel.hidden = key !== nextTab;
    });

    if (nextTab === 'timeline') renderTimeline();
    if (nextTab === 'qa') renderQA();
    if (nextTab === 'tasks') renderTasks();
  }

  tabs.forEach((tab, idx) => {
    tab.addEventListener('click', () => switchTab(tab.dataset.wbTab));
    tab.addEventListener('keydown', (e) => {
      let targetIdx = null;
      if (e.key === 'ArrowDown' || e.key === 'ArrowRight') targetIdx = (idx + 1) % tabs.length;
      if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') targetIdx = (idx - 1 + tabs.length) % tabs.length;
      if (targetIdx !== null) {
        e.preventDefault();
        tabs[targetIdx].focus();
        switchTab(tabs[targetIdx].dataset.wbTab);
      }
    });
  });

  // Initial Hydration
  renderTimeline();
  renderQA();
  renderTasks();
}

function initGallery() {
  const tabs = Array.from(document.querySelectorAll('.gallery-tab'));
  const img = document.getElementById('gallery-img');
  const caption = document.getElementById('gallery-caption');
  const zoomBtn = document.getElementById('gallery-zoom-btn');
  const lightbox = document.getElementById('lightbox');
  const lightboxImg = document.getElementById('lightbox-img');
  const lightboxTitle = document.getElementById('lightbox-title');
  const lightboxClose = document.getElementById('lightbox-close');

  let currentKey = 'timetable';
  let lastTrigger = null;

  function selectShot(key) {
    const shot = SCREENSHOTS[key];
    if (!shot) return;
    currentKey = key;
    img.src = shot.src;
    img.width = shot.width;
    img.height = shot.height;
    img.alt = shot.alt;
    caption.textContent = shot.caption;

    tabs.forEach((tab) => {
      tab.setAttribute('aria-selected', String(tab.dataset.shot === key));
    });
  }

  tabs.forEach((tab, idx) => {
    tab.addEventListener('click', () => selectShot(tab.dataset.shot));
    tab.addEventListener('keydown', (e) => {
      let next = null;
      if (e.key === 'ArrowRight') next = (idx + 1) % tabs.length;
      if (e.key === 'ArrowLeft') next = (idx - 1 + tabs.length) % tabs.length;
      if (next !== null) {
        e.preventDefault();
        tabs[next].focus();
        selectShot(tabs[next].dataset.shot);
      }
    });
  });

  zoomBtn.addEventListener('click', () => {
    const shot = SCREENSHOTS[currentKey];
    lastTrigger = document.activeElement;
    lightboxImg.src = shot.src;
    lightboxImg.alt = shot.alt;
    lightboxTitle.textContent = `BUAA Learn · ${shot.title}`;
    lightbox.showModal();
  });

  function closeLightbox() {
    if (lightbox.open) lightbox.close();
    if (lastTrigger && typeof lastTrigger.focus === 'function') lastTrigger.focus();
  }

  lightboxClose.addEventListener('click', closeLightbox);
  lightbox.addEventListener('click', (e) => {
    if (e.target === lightbox) closeLightbox();
  });
  lightbox.addEventListener('cancel', (e) => {
    e.preventDefault();
    closeLightbox();
  });
}

function initPlatformHint() {
  const ua = navigator.userAgent || '';
  const platform = navigator.userAgentData?.platform || navigator.platform || '';
  const combined = `${ua} ${platform}`;
  let detected = null;

  if (/Android/i.test(combined)) {
    detected = 'android';
  } else if (/Mac/i.test(combined) && !/iPhone|iPad|iPod/i.test(combined)) {
    detected = 'mac';
  } else if (/Win/i.test(combined)) {
    detected = 'win';
  }

  if (!detected) return;
  const card = document.querySelector(`.dl-card[data-platform="${detected}"]`);
  if (!card) return;
  card.classList.add('is-recommended');
  const tag = card.querySelector('.dl-rec-tag');
  if (tag) tag.hidden = false;
}

function initReveal() {
  const nodes = Array.from(document.querySelectorAll('.reveal'));
  if (!nodes.length) return;

  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (reduced || !('IntersectionObserver' in window)) {
    nodes.forEach((n) => n.classList.add('is-visible'));
    return;
  }

  const observer = new IntersectionObserver(
    (entries) => {
      entries.forEach((entry) => {
        if (entry.isIntersecting) {
          entry.target.classList.add('is-visible');
          observer.unobserve(entry.target);
        }
      });
    },
    { threshold: 0.08, rootMargin: '0px 0px -24px 0px' },
  );

  nodes.forEach((n) => observer.observe(n));
}
