// BUAA Learn Landing Page - 2.5D Parallax Engine + Interactive Workbench

const ZHIXUE_CHAPTERS = [
  {
    id: 'zx-0',
    time: '00:02:17',
    end: '00:06:10',
    title: '课程定位与在线实践平台',
    summary: '明确理论讲授与课后在线实操结合的教学节奏，提示前三章示例环境已开放。',
    sourceMeta: '第 10 周周二 · 智学北航章节 #1',
    lines: [
      { time: '00:02:17', text: '这门课理论学时为主，没有单独排实验课，大家课后通过在线平台完成动手练习。' },
      { time: '00:03:04', text: '前三个章节的示例环境今天已经全部开放了，课间我会把入口链接发在群里。', highlight: true },
    ],
  },
  {
    id: 'zx-1',
    time: '00:07:34',
    end: '00:12:40',
    title: '分类、检测与分割的任务边界',
    summary: '比较整图识别、目标定位边框与像素级语义分割三类核心视觉任务的输出粒度。',
    sourceMeta: '第 10 周周二 · 智学北航章节 #2',
    lines: [
      { time: '00:07:34', text: '我们先对比三类基础视觉任务: 分类回答整张图里有什么，检测进一步给出目标边界框。' },
      { time: '00:09:12', text: '语义分割要明确到每一个像素属于哪一类，本质上是空间定位粒度一步步变细。', highlight: true },
    ],
  },
  {
    id: 'zx-2',
    time: '00:12:56',
    end: '00:14:15',
    title: '多模态如何对齐图像与文本',
    summary: '借助图文对比学习把图像编码与语言描述映射到统一向量空间，支持跨模态检索。',
    sourceMeta: '第 10 周周二 · 智学北航章节 #3',
    lines: [
      { time: '00:12:56', text: '为什么模型能听懂画面左下角穿红衣服的骑行者？关键在统一表征空间。' },
      { time: '00:13:22', text: '把图像编码和文本编码投射到同一个向量空间，配对样本拉近、不配对样本推远。', highlight: true },
    ],
  },
  {
    id: 'zx-3',
    time: '00:14:15',
    end: '00:22:46',
    title: '视觉 Transformer 与期末安排',
    summary: '讲解 16x16 Patch 与全局自注意力机制，同时交代 ASGrid 作业平台与考察方式。',
    sourceMeta: '第 10 周周二 · 智学北航章节 #4',
    lines: [
      { time: '00:15:40', text: 'ViT 直接把图切成 16x16 的小块当成词元，加上位置编码后送进自注意力层。', highlight: true },
      { time: '00:22:08', text: '今年考核方式从去年的考试改回考察，期末按大作业提交评定。' },
    ],
  },
];

const TIMELINE_SEGMENTS = [
  {
    id: 'seg-0',
    start: '00:02:17',
    end: '00:06:10',
    percent: 16,
    title: '课程定位与在线实践平台',
    summary: '说明本课程以课堂讲授为主、结合在线平台完成实践练习; 需提前注册账号并熟悉前三章示例。',
    sourceMeta: '第 10 周周二 · 字幕片段 #014-#022',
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
    summary: '对比整图类别判断、目标边界框定位与像素级语义分割三类视觉任务，梳理输出结构差异。',
    sourceMeta: '第 10 周周二 · 字幕片段 #089-#104',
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
    summary: '借助图文对比学习，将图像特征与自然语言描述映射到共享语义空间，让相近语义彼此靠近。',
    sourceMeta: '第 10 周周二 · 字幕片段 #152-#165',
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
    summary: '将图像切分为固定大小 Patch 并附加位置编码，通过多头自注意力直接建立全局依赖。',
    sourceMeta: '第 10 周周二 · 字幕片段 #166-#212',
    lines: [
      { time: '00:14:15', text: '卷积每次只看一个局部感受野，要堆很深才能让图像左上角和右下角产生联系。' },
      { time: '00:15:40', text: 'ViT 直接把图切成 16x16 的小块当成词元，加上位置编码后送进自注意力层。', highlight: true },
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
        '调用 get_lesson_brief 与字幕索引，命中时间段 00:14:15-00:18:20',
        '读取已索引课件 OCR，定位到第 18 页与第 19 页',
      ],
      paragraphs: [
        [
          { text: '老师先从卷积的局部感受野切入: CNN 需要逐层堆叠才能把远处区域的信息传递过来 ' },
          { cite: 'vit-sub-1' },
          { text: '。' },
        ],
        [
          { text: '为解决全局建模问题，ViT 把整张图像切分为固定尺寸的 Patch（例如 16x16），线性投影后类比词元并拼上位置编码 ' },
          { cite: 'vit-slide-18' },
          { text: '，让自注意力在浅层直接计算任意两块的相关性 ' },
          { cite: 'vit-sub-2' },
          { text: '。' },
        ],
      ],
      cites: {
        'vit-sub-1': {
          label: '字幕 14:15',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:14:15-00:14:52',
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
            '图像划分: HxWxC 切分为 N 个 16x16 图像块（Patch）',
            'Patch Embedding: 展平后经线性映射得到固定维度向量',
            'Position Embedding: 保留二维空间相对位置，防止丢失顺序',
          ],
        },
        'vit-sub-2': {
          label: '字幕 15:40',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:15:40-00:17:15',
          title: 'Patch 与全局自注意力对比',
          meta: '第 10 周周二 · 深度学习与智能视觉感知',
          lines: [
            { time: '00:15:40', text: 'ViT 直接把图切成 16x16 的小块当成词元，加上位置编码后送进自注意力层。', highlight: true },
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
        '调用 get_course_deadlines，命中本讲 00:21:30-00:24:10',
        '核对课程安排原话与课堂公告记录',
      ],
      paragraphs: [
        [
          { text: '考核方式已由去年的考试改为考察，期末以大作业形式提交，平时成绩（随堂考勤与提问）约占 10% ' },
          { cite: 'exam-sub-1' },
          { text: '。' },
        ],
        [
          { text: '作业发布与提交平台今年统一调整为 ASGrid 平台（非去年旧平台），后续布置三次作业并含一次生成式模型练习 ' },
          { cite: 'exam-sub-2' },
          { text: '。' },
        ],
      ],
      cites: {
        'exam-sub-1': {
          label: '字幕 22:08',
          kind: 'transcript',
          badge: '课堂原文',
          time: '00:22:08-00:22:46',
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
          time: '00:21:30-00:22:02',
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
      label: '跨课次梳理: 哪些讲提到过特征融合与多尺度？',
      question: '本学期已索引的课次里，哪几节课讲过“多尺度特征融合”，分别怎么展开的？',
      trace: [
        '调用 get_course_digest 跨 8 个已索引课次检索: 多尺度 / FPN / 跳跃连接',
        '聚合第 5 讲、第 8 讲与第 10 讲相关字幕与课件页',
      ],
      paragraphs: [
        [
          { text: '目前共有 3 讲系统讨论过这一主题: 第 5 讲在卷积网络中通过残差与跳跃连接保留浅层高分辨率纹理 ' },
          { cite: 'cross-l5' },
          { text: '；' },
        ],
        [
          { text: '第 8 讲展开了特征金字塔（FPN），自顶向下把高层语义传回低层以检测小目标 ' },
          { cite: 'cross-l8' },
          { text: '；第 10 讲则转向 ViT，用全局自注意力替代手工多尺度堆叠 ' },
          { cite: 'cross-l10' },
          { text: '。' },
        ],
      ],
      cites: {
        'cross-l5': {
          label: '第 5 讲 31:12',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 5 讲 · 00:31:12-00:32:05',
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
            '自底向上路径: 主干网络逐级提取多分辨率特征图',
            '自顶向下路径与横向连接: 高层语义上采样与低层定位融合',
            '每层独立预测，显著提升小目标召回率',
          ],
        },
        'cross-l10': {
          label: '第 10 讲 15:40',
          kind: 'transcript',
          badge: '跨课次原文',
          time: '第 10 讲 · 00:15:40-00:16:30',
          title: 'ViT 的全局依赖建模',
          meta: '第 10 周周二 · 图像理解与多模态',
          lines: [
            { time: '00:15:40', text: 'ViT 直接把图切成 16x16 的小块当成词元，不再靠金字塔逐级扩大感受野，第一层即可全局交互。', highlight: true },
          ],
        },
      },
    },
    {
      id: 'qa-cross-hw',
      label: '汇总这门课目前提过的所有作业与考核要求',
      question: '把前面几节课里老师提过的作业安排和最终成绩构成汇总给我。',
      trace: [
        '调用 get_course_deadlines 扫描 8 讲已提取事项',
        '合并重复口头提醒，按截止顺序排序',
      ],
      paragraphs: [
        [
          { text: '课程共规划三次平时作业，依次覆盖线性分类、卷积网络图像处理（检测或分割方向）以及生成式模型实践 ' },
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
          time: '第 10 讲 · 00:21:30-00:22:00',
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
          time: '第 10 讲 · 00:22:08-00:22:46',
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
    time: '00:03:04-00:04:20',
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
    time: '00:21:45-00:22:04',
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
    time: '00:22:08-00:22:46',
    lines: [
      { time: '00:22:08', text: '本课程考核方式已由去年的考试改回考察，期末统一以大作业形式提交。', highlight: true },
      { time: '00:22:32', text: '平时分约占 10%，依据平时考勤和随堂提问情况评定。' },
    ],
  },
];

const SCREENSHOTS = {
  timetable: {
    src: 'images/hero-overview.png?v=v040-1',
    width: 1272,
    height: 909,
    title: '今日行动台与课程表',
    alt: 'BUAA Learn 课程表视图，按周显示已同步的多门课程卡片与今日高亮',
    caption: '配合「今日」三区块行动台与周视图课表，支持 Cmd/Ctrl+K 快速跳转，点击课程直达全部课次与材料。',
  },
  notes: {
    src: 'images/lesson-notes.png?v=v040-1',
    width: 1272,
    height: 909,
    title: 'AI 资料包与双来源课堂时间轴',
    alt: 'BUAA Learn 三栏课次工作台: 左侧课次目录、中间课堂时间轴笔记、右侧课堂原文核对面板',
    caption: '免 API Key 一键导出单讲 PDF 或多讲 ZIP 资料包；课内同屏查看智学摘要或本地时间轴并核对原话。',
  },
  assistant: {
    src: 'images/lesson-assistant.png?v=v040-1',
    width: 1272,
    height: 909,
    title: '原生 Rust 学习助手 · 带出处课程问答',
    alt: 'BUAA Learn 学习助手界面，包含检索过程折叠条、琥珀色引用徽章与右侧出处抽屉',
    caption: '基于本地 FTS5 全文检索与 6 个只读证据工具作答，输出 7 类交互卡片并在右侧即时核实出处。',
  },
  findings: {
    src: 'images/lesson-findings.png?v=v040-1',
    width: 1272,
    height: 909,
    title: '三类课堂线索初筛与待办流转',
    alt: 'BUAA Learn 跨课程作业与事项汇总清单，支持勾选完成与回课次核对原话',
    caption: '自动初筛作业、考试与课程变动三类线索（可选模型精修），一键加入待办、重要事项或回跳原话。',
  },
  automations: {
    src: 'images/lesson-automations.png?v=v040-1',
    width: 1272,
    height: 909,
    title: '课程自动化与回放增强',
    alt: 'BUAA Learn 课程自动化多课程勾选与自动生成笔记开关列表',
    caption: '按课程勾选自动获取与自动整理，配合独立回放页原生 WebVTT 全屏字幕与 PPT 伴音同步。',
  },
};

const S2_CAPTIONS = [
  '同步周视图课表，按课次直达回放与笔记',
  '三栏课次工作台，同屏读时间轴并核对原话',
  '带安心来源条的学习助手，每条回答可查出处',
];

function createEl(tag, className, text) {
  const el = document.createElement(tag);
  if (className) el.className = className;
  if (text !== undefined) el.textContent = text;
  return el;
}

function clamp(v, min, max) {
  return Math.max(min, Math.min(max, v));
}

function smoothstep(edge0, edge1, x) {
  const t = clamp((x - edge0) / (edge1 - edge0), 0, 1);
  return t * t * (3 - 2 * t);
}

document.addEventListener('DOMContentLoaded', () => {
  initParallaxStage();
  initWorkbench();
  initProductShowcase();
  initPlatformHint();
  initReveal();
});

function initParallaxStage() {
  const track = document.getElementById('parallax-track');
  const stage = document.getElementById('parallax-stage');
  const header = document.getElementById('site-header');
  const brandTop = document.getElementById('brand-top-link');
  const s1Scene = document.getElementById('layer-s1-scene');
  const coverTitle = document.getElementById('cover-title-layer');
  const coverCopy = document.getElementById('cover-copy');
  const s1Mid = document.getElementById('layer-s1-mid');
  const s1NearLeft = document.getElementById('layer-s1-near-left');
  const s1NearRight = document.getElementById('layer-s1-near-right');
  const s2Layer = document.getElementById('s2-layer');
  const s2Scene = document.getElementById('layer-s2-scene');
  const s2FramePersp = document.getElementById('s2-frame-perspective');
  const s2AppFrame = s2FramePersp?.querySelector('.s2-app-frame');
  const s2Screens = Array.from(document.querySelectorAll('.s2-screen'));
  const s2Caption = document.getElementById('s2-caption');
  const s2PaperBridge = document.getElementById('s2-paper-bridge');
  const downloadSection = document.getElementById('download');

  const params = new URLSearchParams(window.location.search);
  const forcedP = params.has('p') ? clamp(parseFloat(params.get('p')) || 0, 0, 1) : null;
  const screenshotMode = params.get('screenshot') === '1';
  const reducedMotion =
    params.get('reducedMotion') === '1' ||
    window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  const finePointer = window.matchMedia('(pointer: fine)').matches && !reducedMotion && !screenshotMode;

  if (reducedMotion) document.body.classList.add('is-reduced-motion');
  if (screenshotMode) document.body.classList.add('is-screenshot-mode');

  let pointerX = 0;
  let pointerY = 0;
  let targetX = 0;
  let targetY = 0;
  let rafId = null;

  function renderFrame(p, settled) {
    const vh = window.innerHeight || 900;
    const isLightHeader = (p >= 0.88 || settled);
    let inDownloadDark = false;
    if (downloadSection) {
      const dlRect = downloadSection.getBoundingClientRect();
      inDownloadDark = dlRect.top <= 76;
    }

    const showHeader = reducedMotion ? (window.scrollY > vh * 0.6) : (p >= 0.04 || settled);
    header.classList.toggle('is-visible', showHeader);
    header.classList.toggle('is-light', showHeader && (reducedMotion ? !inDownloadDark : (isLightHeader && !inDownloadDark)));
    header.inert = !showHeader;

    if (reducedMotion) {
      stage.classList.remove('is-settled');
      s1Scene.style.transform = 'scale(1.04)';
      coverTitle.style.opacity = '1';
      coverTitle.style.visibility = 'visible';
      coverCopy.style.opacity = '1';
      coverCopy.style.visibility = 'visible';
      s1Mid.style.opacity = '1';
      s1Mid.style.visibility = 'visible';
      s1NearLeft.style.visibility = 'visible';
      s1NearRight.style.visibility = 'visible';
      s2Layer.classList.remove('is-active');
      return;
    }

    stage.classList.toggle('is-settled', settled);

    // Phase 1: Scene 1 Layers
    const mx = pointerX * (1 - smoothstep(0.35, 0.65, p));
    const my = pointerY * (1 - smoothstep(0.35, 0.65, p));

    s1Scene.style.transform = `translate3d(${(mx * -10).toFixed(2)}px, ${(-p * 26 + my * -6).toFixed(2)}px, 0) scale(${(1.06 + p * 0.14).toFixed(4)})`;

    const titleOpacity = 1 - smoothstep(0.05, 0.31, p);
    coverTitle.style.opacity = titleOpacity.toFixed(3);
    coverTitle.style.visibility = titleOpacity > 0.01 ? 'visible' : 'hidden';
    coverTitle.style.transform = `translate3d(calc(-50% + ${(mx * 4).toFixed(2)}px), ${(-p * 115 + my * 4).toFixed(2)}px, 0)`;

    const copyOpacity = 1 - smoothstep(0.03, 0.27, p);
    coverCopy.style.opacity = copyOpacity.toFixed(3);
    coverCopy.style.visibility = copyOpacity > 0.01 ? 'visible' : 'hidden';
    coverCopy.style.pointerEvents = copyOpacity > 0.1 ? 'auto' : 'none';
    coverCopy.style.transform = `translate3d(calc(-50% + ${(mx * 6).toFixed(2)}px), ${(-p * 135 + my * 6).toFixed(2)}px, 0)`;

    // Midground walnut desk drops down and pushes closer
    const midVisible = p < 0.48;
    s1Mid.style.visibility = midVisible ? 'visible' : 'hidden';
    if (midVisible) {
      const midFade = 1 - smoothstep(0.28, 0.46, p);
      const midDrop = smoothstep(0, 0.48, p) * 34;
      const midScale = 1.04 + smoothstep(0, 0.48, p) * 0.22;
      s1Mid.style.opacity = midFade.toFixed(3);
      s1Mid.style.transform = `translate3d(${(mx * 16).toFixed(2)}px, calc(${midDrop.toFixed(2)}% + ${(my * 9).toFixed(2)}px), 0) scale(${midScale.toFixed(4)})`;
    }

    // Near-lens window mullions open outward one-way
    const nearVisible = p < 0.44;
    s1NearLeft.style.visibility = nearVisible ? 'visible' : 'hidden';
    s1NearRight.style.visibility = nearVisible ? 'visible' : 'hidden';
    if (nearVisible) {
      const openT = smoothstep(0.02, 0.42, p);
      const wingShift = openT * 118;
      const wingScale = 1.04 + openT * 0.22;
      const blurPx = openT > 0.06 ? (openT * 4.5).toFixed(2) : '0';
      const filterVal = blurPx === '0' ? 'none' : `blur(${blurPx}px)`;

      s1NearLeft.style.transform = `translate3d(calc(${(-wingShift).toFixed(2)}% + ${(mx * 24).toFixed(2)}px), ${(my * 12).toFixed(2)}px, 0) scale(${wingScale.toFixed(4)})`;
      s1NearLeft.style.filter = filterVal;

      s1NearRight.style.transform = `translate3d(calc(${wingShift.toFixed(2)}% + ${(mx * 24).toFixed(2)}px), ${(my * 12).toFixed(2)}px, 0) scale(${wingScale.toFixed(4)})`;
      s1NearRight.style.filter = filterVal;
    } else {
      s1NearLeft.style.filter = 'none';
      s1NearRight.style.filter = 'none';
    }

    // Phase 2: Architectural Aperture Wipe into Scene 2 (zero pre-activation before p=0.36)
    const s2Active = p >= 0.36;
    s2Layer.classList.toggle('is-active', s2Active);
    if (s2Active) {
      const revealT = smoothstep(0.36, 0.58, p);
      if (revealT >= 0.999) {
        s2Layer.style.clipPath = 'none';
      } else {
        const insetY = ((1 - revealT) * 16).toFixed(2);
        const insetX = ((1 - revealT) * 26).toFixed(2);
        const rad = ((1 - revealT) * 14).toFixed(1);
        s2Layer.style.clipPath = `inset(${insetY}% ${insetX}% ${insetY}% ${insetX}% round ${rad}px)`;
      }

      const s2Scale = 1.14 - revealT * 0.08 + Math.max(0, p - 0.58) * 0.06;
      s2Scene.style.transform = `translate3d(${(pointerX * -6).toFixed(2)}px, ${(pointerY * -4).toFixed(2)}px, 0) scale(${s2Scale.toFixed(4)})`;

      if (s2AppFrame) {
        const frameT = smoothstep(0.48, 0.72, p);
        const tilt = (1 - frameT) * 8.5;
        const rise = (1 - frameT) * 42;
        const fScale = 0.93 + frameT * 0.07;
        s2AppFrame.style.transform = `rotateX(${tilt.toFixed(2)}deg) translate3d(0, ${rise.toFixed(2)}px, 0) scale(${fScale.toFixed(4)})`;
        s2AppFrame.style.opacity = smoothstep(0.47, 0.59, p).toFixed(3);
      }

      let activeShot = 0;
      if (p >= 0.82) activeShot = 2;
      else if (p >= 0.66) activeShot = 1;

      s2Screens.forEach((imgEl, i) => imgEl.classList.toggle('is-active', i === activeShot));
      if (s2Caption) s2Caption.textContent = S2_CAPTIONS[activeShot];

      s2PaperBridge.style.opacity = smoothstep(0.84, 1.0, p).toFixed(3);
    }
  }

  function updateFromScroll() {
    const rect = track.getBoundingClientRect();
    const vh = window.innerHeight || 900;
    const maxScroll = Math.max(1, rect.height - vh);
    const scrollP = clamp(-rect.top / maxScroll, 0, 1);
    const p = forcedP !== null ? forcedP : scrollP;
    const settled = forcedP !== null ? false : rect.bottom <= vh + 0.5;
    renderFrame(p, settled);
  }

  function tickPointer() {
    pointerX += (targetX - pointerX) * 0.12;
    pointerY += (targetY - pointerY) * 0.12;
    updateFromScroll();
    if (Math.abs(targetX - pointerX) > 0.002 || Math.abs(targetY - pointerY) > 0.002) {
      rafId = requestAnimationFrame(tickPointer);
    } else {
      rafId = null;
    }
  }

  if (finePointer) {
    window.addEventListener(
      'pointermove',
      (e) => {
        targetX = (e.clientX / Math.max(1, window.innerWidth) - 0.5) * 2;
        targetY = (e.clientY / Math.max(1, window.innerHeight) - 0.5) * 2;
        if (!rafId) rafId = requestAnimationFrame(tickPointer);
      },
      { passive: true },
    );
  }

  if (forcedP !== null && !reducedMotion && !screenshotMode) {
    const rect = track.getBoundingClientRect();
    const vh = window.innerHeight || 900;
    const maxScroll = Math.max(1, rect.height - vh);
    window.scrollTo({ top: Math.round(forcedP * maxScroll), behavior: 'instant' });
  }

  let scrollScheduled = false;
  window.addEventListener(
    'scroll',
    () => {
      if (scrollScheduled) return;
      scrollScheduled = true;
      requestAnimationFrame(() => {
        scrollScheduled = false;
        updateFromScroll();
      });
    },
    { passive: true },
  );

  window.addEventListener('resize', updateFromScroll, { passive: true });

  if (brandTop) {
    brandTop.addEventListener('click', (e) => {
      e.preventDefault();
      window.scrollTo({ top: 0, behavior: reducedMotion ? 'auto' : 'smooth' });
    });
  }

  updateFromScroll();

  // Warm-decode offscreen parallax and app plates after initial paint
  window.addEventListener('load', () => {
    [s2Scene, ...s2Screens].forEach((img) => {
      if (img && typeof img.decode === 'function') {
        img.decode().catch(() => {});
      }
    });
  });

  // Deterministic QA ready flag after fonts + 2 frames
  const markReady = () => {
    requestAnimationFrame(() => {
      updateFromScroll();
      requestAnimationFrame(() => {
        document.body.dataset.qaReady = '1';
      });
    });
  };
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(markReady).catch(markReady);
  } else {
    markReady();
  }
}

function initWorkbench() {
  const tabs = Array.from(document.querySelectorAll('[data-wb-tab]'));
  const panels = {
    timeline: document.getElementById('panel-timeline'),
    qa: document.getElementById('panel-qa'),
    tasks: document.getElementById('panel-tasks'),
  };

  const inspKind = document.getElementById('insp-kind');
  const inspTime = document.getElementById('insp-time');
  const inspBody = document.getElementById('insp-body');
  const inspHint = document.getElementById('insp-hint');

  const sourceBtns = Array.from(document.querySelectorAll('[data-note-source]'));
  const zhixueView = document.getElementById('tl-zhixue-view');
  const localView = document.getElementById('tl-local-view');
  const zhixueChaptersEl = document.getElementById('zhixue-chapters');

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
  let noteSource = 'zhixue';
  let activeZxIdx = 1;
  let activeSegIdx = 1;
  let playing = false;
  let playTimer = null;

  let qaScope = 'lesson';
  let qaIdx = 0;
  let activeCiteKey = null;
  let selectedTaskId = TASKS_DATA[0].id;
  const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;

  function renderInspectorTranscript({ badge, time, title, meta, lines, replayTime }) {
    inspKind.textContent = badge || '课堂原文';
    inspKind.classList.remove('is-slide');
    inspTime.textContent = time;
    inspBody.replaceChildren();

    const h = createEl('h4', 'insp-title', title);
    const m = createEl('div', 'insp-source-meta', meta);
    const list = createEl('div', 'insp-transcript');

    lines.forEach((line) => {
      const row = createEl('div', line.highlight ? 'insp-line is-highlight' : 'insp-line');
      row.append(createEl('time', '', line.time), createEl('span', '', line.text));
      list.append(row);
    });

    inspBody.append(h, m, list);
    if (replayTime) {
      inspBody.append(createEl('div', 'insp-replay-bar', `桌面端可从 ${replayTime} 直接播放回放`));
    }
  }

  function renderInspectorSlide({ badge, time, title, meta, bullets }) {
    inspKind.textContent = badge || '课件出处';
    inspKind.classList.add('is-slide');
    inspTime.textContent = time;
    inspBody.replaceChildren();

    const card = createEl('div', 'insp-slide-card');
    const head = createEl('div', 'insp-slide-header');
    head.append(createEl('span', '', meta), createEl('span', '', 'OCR 已索引'));
    const ul = createEl('ul');
    bullets.forEach((b) => ul.append(createEl('li', '', b)));
    card.append(head, createEl('h4', '', title), ul);

    inspBody.append(card, createEl('div', 'insp-replay-bar', '已绑定对应时间段回放与原版 PPT 截图'));
  }

  function renderZhixueChapters() {
    zhixueChaptersEl.replaceChildren();
    ZHIXUE_CHAPTERS.forEach((chap, idx) => {
      const li = createEl('li', idx === activeZxIdx ? 'zhixue-chapter-row is-active' : 'zhixue-chapter-row');
      li.tabIndex = 0;

      li.append(createEl('span', 'zhixue-time', chap.time));
      const copy = createEl('div', 'zhixue-chapter-copy');
      copy.append(createEl('strong', '', chap.title), createEl('p', '', chap.summary));

      const btn = createEl('button', 'zhixue-quote-link', '核对原话');
      btn.type = 'button';
      btn.addEventListener('click', (e) => {
        e.stopPropagation();
        activeZxIdx = idx;
        renderZhixueChapters();
      });

      li.append(copy, btn);
      li.addEventListener('click', () => {
        activeZxIdx = idx;
        renderZhixueChapters();
      });
      li.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          activeZxIdx = idx;
          renderZhixueChapters();
        }
      });
      zhixueChaptersEl.append(li);
    });

    if (activeTab === 'timeline' && noteSource === 'zhixue') {
      const cur = ZHIXUE_CHAPTERS[activeZxIdx];
      renderInspectorTranscript({
        badge: '课堂原文',
        time: `${cur.time}-${cur.end}`,
        title: cur.title,
        meta: cur.sourceMeta,
        lines: cur.lines,
        replayTime: cur.time,
      });
      inspHint.textContent = '智学北航概要打开即看且零模型费用，点选章节可核对原话';
    }
  }

  function renderLocalTimeline() {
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
        activeSegIdx = idx;
        renderLocalTimeline();
      });
      tlMarkers.append(btn);
    });

    tlList.replaceChildren();
    TIMELINE_SEGMENTS.forEach((item, idx) => {
      const li = createEl('li', idx === activeSegIdx ? 'tl-entry is-active' : 'tl-entry');
      li.tabIndex = 0;

      const top = createEl('div', 'tl-entry-top');
      top.append(createEl('span', 'tl-time-range', `${item.start}-${item.end}`));
      const srcBtn = createEl('button', 'tl-source-btn', '查看原文');
      srcBtn.type = 'button';
      srcBtn.addEventListener('click', (e) => {
        e.stopPropagation();
        stopPlayback();
        activeSegIdx = idx;
        renderLocalTimeline();
      });
      top.append(srcBtn);

      li.append(top, createEl('h4', '', item.title), createEl('p', '', item.summary));
      li.addEventListener('click', () => {
        stopPlayback();
        activeSegIdx = idx;
        renderLocalTimeline();
      });
      li.addEventListener('keydown', (e) => {
        if (e.key === 'Enter' || e.key === ' ') {
          e.preventDefault();
          stopPlayback();
          activeSegIdx = idx;
          renderLocalTimeline();
        }
      });
      tlList.append(li);
    });

    if (activeTab === 'timeline' && noteSource === 'local') {
      renderInspectorTranscript({
        badge: '课堂原文',
        time: `${seg.start}-${seg.end}`,
        title: seg.title,
        meta: seg.sourceMeta,
        lines: seg.lines,
        replayTime: seg.start,
      });
      inspHint.textContent = '点选任意时间段或点击演播，按讲授顺序回看原话';
    }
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

  function switchNoteSource(nextSource) {
    noteSource = nextSource;
    if (nextSource !== 'local') stopPlayback();
    zhixueView.hidden = nextSource !== 'zhixue';
    localView.hidden = nextSource !== 'local';
    sourceBtns.forEach((btn) => {
      const active = btn.dataset.noteSource === nextSource;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-selected', String(active));
    });
    if (nextSource === 'zhixue') renderZhixueChapters();
    else renderLocalTimeline();
  }

  sourceBtns.forEach((btn) => {
    btn.addEventListener('click', () => switchNoteSource(btn.dataset.noteSource));
  });

  tlPlayBtn.addEventListener('click', () => {
    if (playing) {
      stopPlayback();
      return;
    }
    playing = true;
    tlPlayBtn.setAttribute('aria-pressed', 'true');
    tlPlayLabel.textContent = '暂停';
    playTimer = setInterval(() => {
      activeSegIdx = (activeSegIdx + 1) % TIMELINE_SEGMENTS.length;
      renderLocalTimeline();
    }, reducedMotion ? 4200 : 2800);
  });

  tlTrack.addEventListener('click', (e) => {
    const rect = tlTrack.getBoundingClientRect();
    const ratio = clamp((e.clientX - rect.left) / Math.max(1, rect.width), 0, 1);
    const idx = Math.min(TIMELINE_SEGMENTS.length - 1, Math.floor(ratio * TIMELINE_SEGMENTS.length));
    stopPlayback();
    activeSegIdx = idx;
    renderLocalTimeline();
  });

  document.addEventListener('visibilitychange', () => {
    if (document.hidden && playing) stopPlayback();
  });

  function renderQA() {
    const items = QA_DATA[qaScope];
    const current = items[qaIdx] || items[0];
    const citeKeys = Object.keys(current.cites);
    if (!activeCiteKey || !current.cites[activeCiteKey]) {
      activeCiteKey = citeKeys[0];
    }

    qaPromptsEl.replaceChildren();
    items.forEach((item, idx) => {
      const btn = createEl('button', idx === qaIdx ? 'qa-prompt-btn is-active' : 'qa-prompt-btn', item.label);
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
    details.append(createEl('summary', '', `检索过程 · 已核对 ${citeKeys.length} 处来源`));
    const ul = createEl('ul');
    current.trace.forEach((step) => ul.append(createEl('li', '', step)));
    details.append(ul);
    qaThreadEl.append(details);

    const card = createEl('div', 'qa-answer-card');
    current.paragraphs.forEach((parts) => {
      const p = createEl('p');
      parts.forEach((part) => {
        if (part.text) {
          p.append(document.createTextNode(part.text));
        } else if (part.cite) {
          const citeObj = current.cites[part.cite];
          const btn = createEl('button', part.cite === activeCiteKey ? 'cite-btn is-active' : 'cite-btn', citeObj.label);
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

    card.append(createEl('div', 'qa-answer-note', '点击上方任意琥珀色出处标签，可在右侧即时核对原始字幕或课件页。'));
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
        checkbox.setAttribute('aria-label', `标记已完成: ${task.title}`);
        checkbox.addEventListener('change', () => {
          task.done = checkbox.checked;
          renderTasks();
        });

        const content = createEl('div');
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
      inspHint.textContent = '勾选复选框可更新待办状态，点核对原话确认具体要求';
    }
  }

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

    if (nextTab === 'timeline') {
      if (noteSource === 'zhixue') renderZhixueChapters();
      else renderLocalTimeline();
    }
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

  renderZhixueChapters();
  renderLocalTimeline();
  renderQA();
  renderTasks();
}

function initProductShowcase() {
  const items = Array.from(document.querySelectorAll('.product-item'));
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

    items.forEach((btn) => {
      const active = btn.dataset.shot === key;
      btn.classList.toggle('is-active', active);
      btn.setAttribute('aria-selected', String(active));
    });
  }

  items.forEach((btn, idx) => {
    btn.addEventListener('click', () => selectShot(btn.dataset.shot));
    btn.addEventListener('keydown', (e) => {
      let next = null;
      if (e.key === 'ArrowDown' || e.key === 'ArrowRight') next = (idx + 1) % items.length;
      if (e.key === 'ArrowUp' || e.key === 'ArrowLeft') next = (idx - 1 + items.length) % items.length;
      if (next !== null) {
        e.preventDefault();
        items[next].focus();
        selectShot(items[next].dataset.shot);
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
  if (card) card.classList.add('is-recommended');
}

function initReveal() {
  const nodes = Array.from(document.querySelectorAll('.reveal'));
  if (!nodes.length) return;

  const params = new URLSearchParams(window.location.search);
  const reduced =
    params.get('reducedMotion') === '1' ||
    params.get('screenshot') === '1' ||
    window.matchMedia('(prefers-reduced-motion: reduce)').matches;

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
