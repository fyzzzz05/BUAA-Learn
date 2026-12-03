import React, {useEffect, useRef, useState} from 'react';
import {ArrowCounterClockwise, BookOpen, CalendarBlank, CaretRight, CheckSquare, Cursor, MagnifyingGlass, Pause, Play, X} from '@phosphor-icons/react';
import './product-demo.css';

const DURATION = 22000;
const chapters = [['选课', 0], ['回顾', 4000], ['定位', 7000], ['作业', 18000]];
const stills = [650, 3150, 5500, 10400, 14800, 20500];
const notes = [
 {time:'02:10', title:'图像如何变成特征', text:'把像素转化为可计算的特征，建立图像表示。'},
 {time:'07:34', title:'分类、检测与分割', text:'识别图像中的对象，进一步确定位置与边界。'},
 {time:'12:56', title:'多模态如何理解图像', text:'让图像和语言在同一个语义空间里相遇。'},
 {time:'14:15', title:'视觉 Transformer', text:'通过注意力机制，建立图像区域之间的联系。'},
];
const homework = [
 {title:'阅读 Vision Transformer 论文', detail:'选读 · 关注图像分块与位置编码', time:'23:08'},
 {title:'对比三组图文检索结果', detail:'实践 · 记录匹配结果并解释差异', time:'24:32'},
 {title:'解释一个检索匹配错误', detail:'思考 · 从图像与文本的语义关系入手', time:'25:46'},
];

function useDemoClock(root, reduced) {
 const elapsed = useRef(0);
 const [time,setTime] = useState(0);
 const [playing,setPlaying] = useState(true);
 const [visible,setVisible] = useState(false);
 const [pageVisible,setPageVisible] = useState(!document.hidden);
 useEffect(()=>{
  const observer = new IntersectionObserver(([entry])=>setVisible(entry.intersectionRatio >= .25),{threshold:.25});
  observer.observe(root.current);
  const visibility=()=>setPageVisible(!document.hidden);
  document.addEventListener('visibilitychange',visibility);
  return()=>{observer.disconnect();document.removeEventListener('visibilitychange',visibility)};
 },[root]);
 useEffect(()=>{
  if(!playing||!visible||!pageVisible||reduced)return;
  let frame, previous=null;
  const tick=now=>{
   if(previous!==null)elapsed.current=Math.min(DURATION,elapsed.current+(now-previous));
   previous=now;
   setTime(elapsed.current)
   if(elapsed.current<DURATION)frame=requestAnimationFrame(tick);else setPlaying(false);
  };
  frame=requestAnimationFrame(tick);
  return()=>cancelAnimationFrame(frame);
 },[playing,visible,pageVisible,reduced]);
 const seek=(value,play=true)=>{elapsed.current=value;setTime(value);setPlaying(play)};
 const toggle=()=>{if(elapsed.current>=DURATION)seek(0);else setPlaying(value=>!value)};
 return {time,seek,toggle,playing:playing&&!reduced,active:playing&&visible&&pageVisible&&!reduced};
}

// A short acceleration leads into a longer, progressively slower settle.
function focusProgress(t, start, duration) {
 const u = Math.max(0, Math.min(1, (t - start) / duration));
 return 1 - (1 - u) ** 4 * (1 + 4 * u);
}

const subjects = [
 ['高等数学',1,1], ['线性代数',2,1], ['概率论',3,2], ['大学英语',4,1],
 ['数据结构',1,3], ['计算机视觉导论',2,3], ['机器学习',4,3], ['算法设计',5,2],
];
function Schedule() {
 return <><header><small>2026 年秋季学期</small><h3>课程表</h3></header>
 <div className="film-week"><strong>第 9 周</strong><span>10.26 — 11.01</span></div>
 <div className="film-grid"><span/>{Array.from('一二三四五六日', (day,i)=><b className={'day day-'+(i+1)} key={day}>周{day}</b>)}
 {['08:00','10:00','14:00','16:00'].map((hour,i)=><time key={hour} style={{gridRow:i+2,gridColumn:1}}>{hour}</time>)}
 {subjects.map(([name,day,slot])=><div key={name} className={'subject day-'+day+(name==='计算机视觉导论'?' chosen':'')} style={{gridColumn:day+1,gridRow:slot+1}} data-point={name==='计算机视觉导论'?'course':undefined}>{name}</div>)}
 </div></>;
}
function Course({selected}) {
 return <><header><small>本学期课程</small><h3>计算机视觉导论</h3></header>
 <div className="film-course"><div className="film-directory"><strong>课程目录</strong>
 {['图像特征与表示','图像理解与多模态','视觉模型的训练'].map((title,i)=><div key={title} data-point={i===1?'lesson':undefined} className={i===1&&selected?'selected':''}><small>第 {i+3} 讲</small>{title}</div>)}</div>
 {selected&&<div className="film-detail"><small>第 4 讲 · 周二 14:00</small><h4>图像理解与多模态</h4><p>笔记已生成</p><strong className="film-primary" data-point="read">继续阅读 <CaretRight/></strong></div>}</div></>;
}
function Notes({t}) {
 const query='多模态'.slice(0,Math.max(0,Math.floor((t-7.68)*4)));
 const found=query.length===3;
 return <><header><small>计算机视觉导论 / 第 4 讲</small><h3>学习笔记</h3></header>
 <div className="film-toolbar"><strong>课堂时间轴</strong>{t>=7&&<span className="film-search" data-point="search"><MagnifyingGlass/>{query||'在页面中查找'}{found&&<small>1 个结果</small>}</span>}</div>
 <div className="film-notes"><div style={{transform:'translateY(-'+(focusProgress(t,8.45,.48)*2.8)+'em)'}}>
 {notes.map(({time,title,text},i)=><article key={time} className={found&&i===2?'matched':''}><time>{time}</time><div><h4>{found&&i===2?<><mark>多模态</mark>如何理解图像</>:title}</h4><p>{text}</p><span data-point={i===2?'source':undefined} className="film-link">查看原话 <CaretRight/></span></div></article>)}</div></div></>;
}
function Source({t}) {
 const seconds=776+Math.floor(Math.max(0,t-12.72));
 return <><header><small>计算机视觉导论 / 第 4 讲</small><h3>课堂文本</h3><X className="film-close" data-point="close"/></header>
 <div className="film-source"><div className="film-quotes"><strong>原始识别文本</strong>
 {['接下来，我们把图像与语言放在一起看。','图像与文字被映射到同一个语义空间，让含义相近的内容彼此靠近。','因此，我们可以用一句话去检索相关的图像。'].map((line,i)=><div key={line} className={i===1?'matched':''}><time>{['12:48','12:56','13:16'][i]}</time><p>{line}</p></div>)}</div>
 <div className="film-replay"><div className="film-slide"><small>计算机视觉导论</small><h4>图像与语言的对齐</h4><svg viewBox="0 0 180 77" aria-hidden="true"><path d="M12 6v60h154 M32 50l20 -6 M95 32l16 -12" fill="none" stroke="currentColor"/><g fill="#a5cafe"><circle cx="32" cy="50" r="5"/><circle cx="95" cy="32" r="5"/></g><g fill="#ffd196"><path d="m52 37 6 7-6 7-6-7zM111 13l6 7-6 7-6-7z"/></g></svg><span>● 图像　◆ 文本</span></div>
 <div className="film-video" data-point="video">{t<12.72?<><Play/> 从 12:56 播放回放</>:<><Pause/> {Math.floor(seconds/60)}:{String(seconds%60).padStart(2,'0')} / 45:00</>}<div><i style={{width:seconds/2700*100+'%'}}/></div></div></div></div></>;
}
function Tasks() {
 return <><header><small>计算机视觉导论 / 第 4 讲</small><h3>作业与事项</h3></header><div className="film-toolbar"><strong>课堂作业</strong><small>3 项未完成</small></div>
 {homework.map(({title,detail,time})=><article className="film-task" key={time}><i/><div><h4>{title}</h4><p>{detail}</p><span className="film-link">{time}　查看课堂来源 <CaretRight/></span></div></article>)}</>;
}
function Pointer({camera,target,click,visible}) {
 const ref=useRef(null);
 useEffect(()=>{
  const stage=camera.current;
  const position=()=>{
   const node=Array.from(stage.querySelectorAll('[data-point]')).find(el=>el.dataset.point===target && el.getClientRects().length);
   if(!node)return;
   const rect=node.getBoundingClientRect(), box=stage.getBoundingClientRect();
   ref.current.style.left=(rect.left-box.left+rect.width*.65)/box.width*100+'%';
   ref.current.style.top=(rect.top-box.top+rect.height*.62)/box.height*100+'%';
  };
  position();
  const observer=new ResizeObserver(position);
  observer.observe(stage);
  return ()=>observer.disconnect();
 },[camera,target]);
 return <span ref={ref} className={'film-pointer'+(visible?' visible':'')+(click?' pressed':'')}><Cursor weight="fill"/></span>;
}
export function ProductDemo({reduced}) {
 const root=useRef(null),camera=useRef(null);
 useEffect(()=>{
  if(window.location.hash==='#scenes') root.current.closest('section').scrollIntoView({behavior:'instant'});
 },[]);
 const {time,seek,toggle,playing,active}=useDemoClock(root,reduced);
 const t=time/1000,ended=time===DURATION;
 const page=t<1.43?'schedule':t<4?'course':t<12?'notes':t<17.92?'source':t<18.56?'course':'tasks';
 const target=t<.52?'park':t<1.43?'course':t<2.63?'lesson':t<4?'read':t<7?'park':t<10.8?'search':t<12?'source':t<17.28?'video':t<17.92?'close':t<18.56?'work':'park';
 const click=[1.28,2.48,3.84,7.58,11.84,12.72,17.76,18.42].some(moment=>t>=moment&&t<moment+.13);
 const visible=t>.3 && (t<4||t>=7&&t<12.95||t>=17.28&&t<18.68);
 const scale=1+.18*focusProgress(t,8.88,.78)*(1-focusProgress(t,17.92,.52));
 const chapter=chapters.findLastIndex(([,start])=>time>=start);
 const still=Math.max(0,stills.findLastIndex(value=>time>=value));
 return <section id="scenes" className="shell product-demo" aria-labelledby="scenes-title">
 <div className="film-heading"><h2 id="scenes-title">从课表开始，回顾一节课。</h2></div>
 <div className="film" ref={root}><div className="film-bar"><b><img src="/images/buaa-learn-icon.svg" alt=""/>BUAA Learn</b><span>示例课堂</span></div>
 <div className="film-window" role="img" aria-label={{schedule:'周二 14:00，计算机视觉导论',course:'第 4 讲，图像理解与多模态，笔记已生成',notes:t<8.43?'学习笔记，课堂时间轴':'在 12:56 找到多模态，查看原话',source:'课堂文本与回放：图像与文字被映射到同一个语义空间',tasks:'三项未完成作业：阅读 ViT 论文、对比图文检索结果、解释一个匹配错误'}[page]}>
 <div aria-hidden="true" ref={camera} className={'film-camera page-'+page} style={{'--zoom':reduced?1:scale,transformOrigin:'78% 58%'}}>
 <aside>{[[CalendarBlank,'课程表','schedule'],[BookOpen,'本学期课程','course'],[CheckSquare,'作业与事项','tasks']].map(([Icon,label,id])=><div key={id} className={(page==='notes'||page==='source'?'course':page)===id?'selected':''} data-point={id==='tasks'?'work':undefined}><Icon/>{label}</div>)}</aside>
 <div className="film-body">{page==='schedule'?<Schedule/>:page==='course'?<Course selected={t>=2.48}/>:page==='notes'?<Notes t={t}/>:page==='source'?<Source t={t}/>:<Tasks/>}
 {page==='course'&&<span className="film-mobile-work" data-point="work">作业与事项 <CaretRight/></span>}</div>
 <i className="film-park" data-point="park"/><Pointer camera={camera} target={target} click={click} visible={visible&&!reduced}/></div></div>
 <div className={'film-controls'+(active?' running':'')}><div className="film-progress"><i style={{width:time/DURATION*100+'%'}}/></div>
 <div className="film-buttons">{reduced?<><button disabled={still===0} onClick={()=>seek(stills[still-1],false)}>上一步</button><button disabled={still===stills.length-1} onClick={()=>seek(stills[still+1],false)}>下一步</button></>:<>{!ended&&<button aria-label={playing?'暂停动画':'播放动画'} onClick={toggle}>{playing?<Pause/>:<Play/>}</button>}<button aria-label="重播动画" onClick={()=>seek(0)}><ArrowCounterClockwise/></button></>}
 <time>00:{String(Math.floor(t)).padStart(2,'0')} / 00:22</time></div>
 <div className="film-chapters" role="group" aria-label="演示章节">{chapters.map(([title,start],i)=><button key={title} aria-pressed={chapter===i} onClick={()=>seek(reduced?[650,5500,10400,20500][i]:start,!reduced)}>{title}</button>)}</div></div></div></section>;
}
