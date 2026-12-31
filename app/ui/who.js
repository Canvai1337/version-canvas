'use strict';
/* 是哪个 AI 做的：图标、名字，和项目的来历。存档认署名，项目再加上本机的对话记录（origin.rs 只看位置和时间） */
const AI={claude:'Claude Code',codex:'Codex',antigravity:'Antigravity',dsh:'DSH'};
const aiName=k=>k==='dot'?'Dot':AI[k]||k, aiNames=l=>l.map(aiName).join('、');
/* 网页里的图标；认不出的是问号，不认识的工具用首字 */
function face(k,parent){if(AI[k]){const i=h('img','face',null,parent);i.src=`ai/${k}.png`;i.alt=AI[k];return i}
  const e=h('span','face '+(k?'odd':'huh'),k?[...k][0]:'?',parent);e.setAttribute('role','img');e.setAttribute('aria-label',k||'不确定');return e}
/* 画布上的图标 */
function mark(g,k,x,y,s){if(AI[k])return el('image',{href:`ai/${k}.png`,x:x-s/2,y:y-s/2,width:s,height:s},g);
  return el('text',{class:'odd',x,y:y+s*.3,style:`font-size:${s*.8}px`},g,[...k][0])}
/* 一条线上有谁，按先后。都没署名时，支线名是按约定起的就认名字 */
function crew(ch){if(ch.crew)return ch.crew;const l=[...new Set(ch.list.flatMap(n=>n.ai||[]))],m=/^试-(Claude|Codex|Antigravity|DSH|Dot)-/i.exec(ch.name||'');
  return ch.crew=l.length||!m?l:[m[1].toLowerCase()]}

/* ---------- 项目是谁开始的 ---------- */
let origins={},oText='';
async function loadOrigins(){try{const o=await call('origins'),t=JSON.stringify(o);if(t!==oText){oText=t;origins=o;list()}}catch{}}
/* 每家一行：[谁, 最早, 最近]，早的在前。old：最早的存档没署名，又比找到的记录都早，说明开头是谁没法确定 */
function past(r){if(r.past?.o===origins)return r.past;const m=new Map(),add=(k,a,b)=>{const x=m.get(k);x?(x[1]=Math.min(x[1],a),x[2]=Math.max(x[2],b)):m.set(k,[k,a,b])};
  for(const[k,a,b]of origins[r.path]?.ai||[])add(k,a,b);for(const c of r.commits)if(c.ai?.length){const t=Date.parse(c.d);c.ai.forEach(k=>add(k,t,t))}
  const l=[...m.values()].sort((a,b)=>a[1]-b[1]),t0=Date.parse(r.commits[0]?.d||'');
  return r.past={o:origins,l,old:l.length&&t0<l[0][1]?t0:0,near:origins[r.path]?.near}}
const starter=r=>{const p=past(r);return p.old?null:p.l[0]?.[0]};
const day=t=>{const d=new Date(t);return`${d.getFullYear()===new Date().getFullYear()?'':d.getFullYear()+'年'}${d.getMonth()+1}月${d.getDate()}日`};
function about(r,b){const p=past(r),last=p.l.reduce((a,x)=>!a||x[2]>a[2]?x:a,null);
  for(const x of p.l){const e=h('div','ln',null,b);face(x[0],e);h('b','',aiName(x[0]),e);h('span','',day(x[1])===day(x[2])?day(x[1]):`${day(x[1])} 到 ${day(x[2])}`,e);
    const t=[x===p.l[0]&&!p.old?'最早':'',x===last?'最近':''].filter(Boolean).join('、');h('em','',p.l.length>1||p.old?t:'',e)}
  if(p.old)h('p','k',`开头是谁不确定：${day(p.old)} 就有存档了，那次没署名，也没找到更早的对话`,b);
  if(!p.l.length)h('p','','不确定是哪个 AI 开始的',b);
  if(p.near)h('p','k',`对话不在这个文件夹里。上层文件夹「${p.near[0]}」里有 ${aiNames(p.near[1])} 的对话，可以去那里找`,b);else if(!p.l.length)h('p','k','没找到对话记录，存档也没署名',b)}
let whoT;
function hint(w,r){const b=$('who'),off=()=>{clearTimeout(whoT);b.hidden=true};
  const on=()=>{clearTimeout(whoT);whoT=setTimeout(()=>{if(!w.isConnected||!gitActive()||$('gpTrees').hidden||!$('menu').hidden)return;b.replaceChildren();about(r,b);if(!r.demo)h('p','k',r.path,b);b.hidden=false;const q=w.getBoundingClientRect();b.style.left=Math.max(8,Math.min(q.right+10,innerWidth-b.offsetWidth-8))+'px';b.style.top=Math.max(8,Math.min(q.top,innerHeight-b.offsetHeight-8))+'px'},b.hidden?350:60)};
  w.addEventListener('pointerenter',on);w.addEventListener('pointerleave',off);w.addEventListener('pointerdown',off);w.addEventListener('focusin',e=>{if(e.target.matches(':focus-visible'))on()});w.addEventListener('focusout',off)}
