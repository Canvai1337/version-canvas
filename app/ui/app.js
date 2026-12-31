'use strict';
let busyCalls=0; // 正在等底层做的事有几件；换新版要等它们都完
const call=async(cmd,args)=>{const own=/^(newer|prepare|not_now|hand_over|arrived?)$/.test(cmd);if(!own)busyCalls++;try{return await window.__TAURI__.core.invoke(cmd,args)}finally{if(!own)busyCalls--}};
const $=id=>document.getElementById(id), NS='http://www.w3.org/2000/svg';
const S=160, L=170, R=20;
// 大图直接使用主题变量，小地图仅在绘制时读取一次解析后的调色盘。
const COLORS=Array.from({length:7},(_,index)=>'var(--git-'+index+')');
const gitMotion=()=>!document.hidden&&document.documentElement.dataset.motion!=='reduce'&&gitActive();
const FAR=.6, LANE=54; // 缩到 FAR 以下改成按日期分段；这时线与线至少隔 LANE 像素
const ky=(k=view.k)=>k<FAR?Math.max(k,LANE/L):k;
let repo,G,view={x:0,y:0,k:1},sel=null,hits=[],hi=0,gitSearchOpened=false;
const gitHitNodes=new Set();

function el(t,a={},parent,txt){const e=document.createElementNS(NS,t);for(const k in a)e.setAttribute(k,a[k]);if(txt!=null)e.textContent=txt;parent&&parent.append(e);return e}
function h(t,cls,txt,parent){const e=document.createElement(t);if(cls)e.className=cls;if(txt!=null)e.textContent=txt;parent&&parent.append(e);return e}

/* 把提交拆成一条条线：主线先走，其余分支挂在下面 */
function layout(r,fold){
  const by=new Map(r.commits.map((c,i)=>[c.h,{...c,i,x:i*S}])), nodes=[...by.values()], chains=[];
  const walk=(tip,name,ref)=>{const list=[];let c=by.get(tip);
    while(c&&!c.ch){list.push(c);c=by.get(c.p[0])}
    if(!list.length)return null;
    const ch={name,ref,list:list.reverse(),from:c||null,into:null,id:chains.length};
    list.forEach((n,j)=>{n.ch=ch;n.no=j+1});chains.push(ch);return ch};
  walk(r.branches[r.main],r.main,true);
  Object.entries(r.branches).filter(([n])=>n!==r.main)
    .sort((a,b)=>(by.get(a[1])?.i??0)-(by.get(b[1])?.i??0)).forEach(([n,s])=>walk(s,n,true));
  for(let i=nodes.length-1;i>=0;i--)for(const p of nodes[i].p.slice(1)){ // 已删掉名字、但合进来过的分支
    const m=/branch '([^']+)'|把「([^」]+)」合进/.exec(nodes[i].s);walk(p,m?m[1]||m[2]:'已合并的线',false)}
  nodes.filter(n=>!n.ch).reverse().forEach(n=>{if(!n.ch)walk(n.h,'没有名字的线',false)});
  for(const n of nodes)for(const p of n.p.slice(1)){const q=by.get(p);
    if(q&&q.ch!==n.ch&&q===q.ch.list.at(-1)&&!q.ch.into)q.ch.into=n}
  // 每个存档是在主线哪个节点进来的（via）。跟着别的线一起进来的也算，所以一路往回找，不只看直接合进来的那条
  for(const m of chains[0]?.list||[]){const q=m.p.slice(1);while(q.length){const n=by.get(q.pop());if(n&&n.ch.id&&!n.via){n.via=m;q.push(...n.p)}}}
  for(const c of chains)c.via=c.id?c.list.at(-1).via:null;
  // 能收起的：已经合完、你不在上面、没插旗，也没有别的线从它那里分出来
  const flagged=new Set((r.flags||[]).map(f=>f[1]));let can=new Set(chains.filter(c=>c.id&&(c.into||c.via)&&!c.list.some(n=>n.h===r.head_sha||flagged.has(n.h))));
  for(let k=-1;k!==can.size;){k=can.size;for(const c of chains)if(!can.has(c))for(const x of[c.from,c.into])if(x)can.delete(x.ch)}
  const all=nodes.slice(),foldable=can.size;if(fold){can.forEach(c=>{c.hide=true});can.forEach(c=>{const n=c.into&&!c.into.ch.hide?c.into:c.via;if(n)(n.packed||=[]).push(c.name)});
    nodes.splice(0,nodes.length,...nodes.filter(n=>!n.ch.hide));nodes.forEach((n,i)=>{n.i=i;n.x=i*S});chains.splice(0,chains.length,...chains.filter(c=>!c.hide))}
  const lanes=[];
  chains.forEach((c,j)=>{c.ci=j?(j-1)%6+1:0;c.color=COLORS[c.ci];c.lane=0;if(!j)return;
    const last=c.list.at(-1),a=(c.from?c.from.i:c.list[0].i),b=Math.max(c.into?c.into.i:last.i+1.6,c.list[0].i+1.2);
    let k=0;while((lanes[k]||=[]).some(([s,e])=>a<e&&b>s))k++;lanes[k].push([a,b]);c.lane=k+1});
  nodes.forEach(n=>{n.y=n.ch.lane*L;for(const h of n.p.slice(1))if(by.get(h)?.ch.lane>n.ch.lane)n.dl=1}); // dl、dr：左下、右下有线经过，说明文字要让开
  chains.forEach(c=>{if(c.from&&c.lane>c.from.ch.lane)c.from.dr=1});
  const pts=new Map(),flags=new Map();for(const p of r.points||[]){const k=p.p[0];pts.has(k)?pts.get(k).push(p):pts.set(k,[p])}for(const[f,h]of r.flags||[])flags.has(h)?flags.get(h).push(f):flags.set(h,[f]);
  return{all,foldable,pts,flags,nodes,by,chains,rows:lanes.length+1,w:Math.max(0,nodes.length-1)*S};
}
const vw=ch=>ch.charCodeAt(0)>255?1:.59;
const vs=t=>[...t].reduce((a,c)=>a+vw(c),0);
function wrap(s,max=10,rows=3){const out=[''];let w=0;const tw=vs(s),ln=Math.ceil(tw/max);if(ln>1&&ln<=rows)max=Math.min(max,tw/ln+1.2); // 各行尽量一样长
  const bits=(s.match(/[（「『【《“]*(?:[\x21-\x7e]+|[^])[、，。：；！？）」』】》”…]*/gu)||[]).flatMap(t=>vs(t)>max?[...t]:[t]);
  for(const ch of bits){if(!w&&ch===' ')continue;if(w+vs(ch)>max){if(out.length===rows){out[rows-1]=out[rows-1].slice(0,-1)+'…';break}out.push('');w=0}out[out.length-1]+=ch;w+=vs(ch)}return out}
const width=s=>[...s].reduce((a,c)=>a+vw(c),0)*13;

function pill(g,x,y,text,c,anchorEnd){const full=text;text=refLabel.compact(text,21);const who=crew(c),tw=width(text),w=tw+22+who.length*19,o=el('g',{transform:`translate(${x},${y})`},g),p=el('g',{class:'pill',style:`--c:${c.color}`},o),dx=anchorEnd?-w:0;
  el('rect',{x:dx,y:-13,width:w,height:26,rx:7},p);
  el('text',{x:dx+11,y:4.5},p,text);who.forEach((k,i)=>mark(p,k,dx+tw+24+i*19,0,15));el('title',{},p,full+' · '+(who.length?`${aiNames(who)} 做的`:'不确定是哪个 AI 做的'))}

/* 先算好所有位置；真正画的时候只画看得见的一段，几千个存档也不卡 */
const BEND=S*.68;
// 只向 SVG 交付缓冲视口内的曲线段，避免为几万像素高的支线保留整条路径。
function clipEdge(x0,y0,x1,y1,merge,frame){
  const [left,right,top,bottom]=frame;
  if(x0>right||x1<left||Math.min(y0,y1)>bottom||Math.max(y0,y1)<top)return '';
  const line=(a,b,y)=>y<top||y>bottom||a>=right||b<=left||a===b?'':'M'+Math.max(a,left)+' '+y+'H'+Math.min(b,right);
  if(y0===y1)return line(x0,x1,y0);
  const span=Math.min(BEND,x1-x0);
  const a=merge?x1-span:x0,b=a+span;
  const horizontal=merge?line(x0,a,y0):line(b,x1,y1);
  if(b<left||a>right)return horizontal;
  // 三次贝塞尔的纵坐标是 y0+(y1-y0)t²(3-2t)，单调，截取后保持原边的切线。
  const delta=y1-y0;
  function at(y){
    const s=(y-y0)/delta;
    if(s<=0)return 0;if(s>=1)return 1;
    let lo=0,hi=1;
    for(let i=0;i<24;i++){
      const t=(lo+hi)/2;
      if(t*t*(3-2*t)<s)lo=t;else hi=t
    }
    return (lo+hi)/2
  }
  const u=at(delta>0?top:bottom),v=at(delta>0?bottom:top);
  if(v<=u)return horizontal;
  const xy=(t,k)=>[a+span*(t*(1.5+t*(t-1.5))+k*(.5-t+t*t)),y0+delta*(t*t*(3-2*t)+k*2*t*(1-t))].join(' ');
  return horizontal+'M'+xy(u,0)+'C'+xy(u,v-u)+' '+xy(v,u-v)+' '+xy(v,0)
}
function noteSlot(row,i,tip){return tip?i:(row+i)%4}
const stroke=(g,d,c,main,dash)=>el('path',{class:main?'edge main':'edge',d,stroke:c,...(dash?{'stroke-dasharray':'2 9'}:{})},g);
// Git 记录提交时的时区。日期分组、时间轴和详情要与发展路线统一按当前电脑的时区阅读。
function commitLocalTime(source){
  const d=new Date(source);
  if(!Number.isFinite(d.getTime()))return '';
  const pad=n=>String(n).padStart(2,'0');
  return [d.getFullYear(),pad(d.getMonth()+1),pad(d.getDate())].join('-')+' '+pad(d.getHours())+':'+pad(d.getMinutes())
}
function draw(){
  const g=$('world');g.replaceChildren();G.E=el('g',{class:'near'},g);G.N=el('g',{class:'near'},g);G.L=el('g',{class:'over'},g);G.F=el('g',{class:'over'},g);G.win=G.fwin=null;G.minx=-60;
  const hd=G.hd=G.by.get(repo.head_sha),at={};Object.entries(repo.branches).forEach(([b,s])=>(at[s]||=[]).push(b));
  G.ghost=hd&&repo.dirty&&hd===hd.ch.list.at(-1)&&!hd.ch.into;G.long=[];let day='';
  for(const n of G.nodes){const d=n.localDay=commitLocalTime(n.d).slice(0,10);n.day1=d!==day;day=d;n.g=n.t=null;
    const aliases=(at[n.h]||[]).filter(b=>b!==n.ch.name);
    const packed=n.packed||[];
    n.notes=[];
    if(n===hd)n.notes.push('▲ 你在这里');
    if(packed.length)n.notes.push(note(n,packed.length===1?'收起 · '+wrap(packed[0],8,1)[0]:'收起了 '+packed.length+' 条支线'));
    if(aliases.length)n.notes.push(note(n,aliases.length===1?'支线 · '+wrap(aliases[0],8,1)[0]:aliases.length+' 条分支停在此处'));
    n.detail=[...packed,...aliases].slice(0,8).join('、');
    n.p.forEach((h,j)=>{const p=G.by.get(h);if(p&&!p.ch.hide&&n.i-p.i>1)G.long.push([p,n,j])})}
  for(const c of G.chains){
    let row=0;
    for(const n of c.list){n.row=row;row+=n.notes.length}
  }
}
function drawNear(a,b,top,bottom){
  const dense=view.k<.84;
  G.dense=dense;G.win=[a,b,top,bottom];
  for(const n of G.shown||[]){n.g=n.t=null}
  G.E.replaceChildren();G.N.replaceChildren();
  const E=G.E,T=el('g',{},G.N),N=el('g',{},G.N),P=el('g',{},G.N),hd=G.hd,i0=Math.max(0,Math.floor(a/S)),i1=Math.min(G.nodes.length-1,Math.ceil(b/S));
  const slice=G.nodes.slice(i0,i1+1),show=G.shown=slice.filter(n=>n.y>=top&&n.y<=bottom),es=G.long.filter(([p,n])=>p.x<b&&n.x>a);
  for(const n of G.nodes.slice(i0,i1+2))n.p.forEach((h,j)=>{const p=G.by.get(h);if(p&&!p.ch.hide&&n.i-p.i===1)es.push([p,n,j])});
  es.sort((x,y)=>y[1].ch.lane-x[1].ch.lane).forEach(([p,n,j])=>{const c=j&&p.ch!==n.ch?p.ch.color:n.ch.color,m=!n.ch.id&&p.ch===n.ch;const d=clipEdge(p.x,p.y,n.x,n.y,j,G.win);if(d)stroke(E,d,c,m)});
  if(top<=-160&&bottom>=-160)for(const n of slice){
    if(n.day1){el('text',{class:'day',x:n.x,y:-160},T,dayName(n.localDay));el('path',{class:'tick',d:'M'+n.x+' -150V-142'},T)}
  }
  for(const n of show){
    const c=n.ch,main=!c.id,tip=n===hd,first=n===c.list[0],last=n===c.list.at(-1);
    const side=main||n.dl&&n.dr?0:n.dr?-1:n.dl?1:0,rows=wrap(n.s,dense?(side?5:7):(side?7:10),dense?2:(side?4:3)),tx=side*20;
    const o=el('g',{class:'node'+(tip?' tip':'')+(n===sel?' sel':'')+(G.fresh?.has(n.h)?' new':''),transform:`translate(${n.x},${n.y})`,style:`--c:${c.color};--d:${Math.max(0,n.x-a)/(b-a)}`,tabindex:0,role:'button','aria-label':n.s},N);
    o.classList.toggle('gp-match',n===hits[hi]);
    const t=n.t=el('text',{class:'ttl'+(gitHitNodes.has(n)?' hit':'')},o);rows.forEach((s,i)=>el('tspan',{x:tx,y:main?-32-(rows.length-1-i)*(dense?22:18):52+i*(dense?22:18)},t,s));
    const fl=G.flags.get(n.h);if(fl)flagText(o,tx,main?-34-rows.length*(dense?22:18):54+rows.length*(dense?22:18),fl);
    const q=el('g',{class:'in'},o);el('circle',{class:'pad',r:R+4},q);el('circle',{class:'ring',r:17},q);el('circle',{class:'c',r:8},q);
    const ai=n.ai||[],k0=tip?1.25:1;if(ai.length){o.classList.add('by');mark(q,ai[0],0,0,16*k0);if(ai[1])mark(q,ai[1],11*k0,9*k0,11)}else el('text',{class:'huh',y:3.6},q,'?');
    if(n.p.length>1)el('circle',{class:'mg',r:12},q);
    el('text',{class:'num',y:tip?34:30},q,n.no);el('title',{},o,n.s+'\n'+(ai.length?aiNames(ai)+' 做的':'不确定是哪个 AI 做的'));o.dataset.h=n.h;n.g=o;
    if(main&&last)pill(P,n.x-30,-118,`主线 ${c.name}`,c);
    if(!main&&first)pill(P,n.x-26,n.y-46,c.name,c);
    if(!main&&last&&!c.into&&!(G.ghost&&tip)){if(!c.via)stroke(E,`M${n.x} ${n.y}H${n.x+S*.62}`,c.color,false,true);el('text',{class:'note',x:n.x+(c.via&&!G.pts.has(n.h)?28:S*.7),y:n.y+5},T,c.via?'内容已在主线里':'还没合回主线')}
    n.notes.forEach((s,i)=>{
      const here=tip&&!i,slot=noteSlot(n.row,i,tip);
      const y=main?52+slot*20:n.y+52+rows.length*(dense?22:18)+(fl?20:0)+i*18;
      const label=el('text',{class:here?'note here':'note',x:n.x+tx,y,'text-anchor':'middle'},T,s);
      if(n.detail&&!here)el('title',{},label,n.detail)
    });
  }
  for(const n of show){const l=G.pts.get(n.h);if(!l)continue;const o=el('g',{class:'node auto',transform:`translate(${n.x+S/2},${n.y})`,tabindex:0,role:'button','aria-label':`${l.length} 个备份点`},N);o.dataset.p=l[0].h;
    el('circle',{class:'pad',r:15},o);el('circle',{class:'c',r:4},o);el('text',{class:'num',y:22},o,l.length>1?`${l.length} 个备份`:'备份');el('title',{},o,`${l.length} 个备份点，最近的是 ${clock(l[0].d)}`)}
  if(G.ghost&&hd.i>=i0&&hd.i<=i1&&hd.y>=top&&hd.y<=bottom){const x=hd.x+S,y=hd.y;stroke(E,`M${hd.x} ${y}H${x}`,'var(--warn)',false,true);
    const o=el('g',{class:'node ghost',transform:`translate(${x},${y})`,tabindex:0,role:'button','aria-label':'把没存的改动存一版'},N),q=el('g',{class:'in'},o);
    el('circle',{class:'pad',r:R+4},q);el('circle',{class:'c',r:13},q);el('text',{class:'num',y:5.5},q,'+');
    el('text',{class:'note wn',x:0,y:36,'text-anchor':'middle'},o,repo.dirty+' 处未存');
    el('title',{},o,'核对未存文件并预览存档')}
}

const flagText=(g,x,y,l)=>{const t=l.join('、');return el('text',{class:'flag',x,y},g,'⚑ '+(vs(t)>12?wrap(t,11,1)[0]:t))};
const dayName=d=>!d?'日期未知':d.slice(0,4)===G.nodes.at(-1).localDay.slice(0,4)?+d.slice(5,7)+'月'+(+d.slice(8,10))+'日':d;
const note=(n,t)=>{G.minx=Math.min(G.minx,n.x+8-width(t)*12/13);return t}; // 记下最靠左的字，免得被左边栏挡住

/* 缩小后的样子：每条线上同一天的存档合成一段，字的大小不跟着缩 */
function drawFar(a,b,top,bottom){
  const F=G.F,k=view.k,Y=ky();G.fk=k;G.fwin=[a,b,top,bottom];F.replaceChildren();G.L.replaceChildren();
  const inside=n=>n&&n.x>=a&&n.x<=b&&n.y>=top&&n.y<=bottom;
  const edge=(p,n,j)=>clipEdge(p.x,p.y,n.x,n.y,j,G.fwin);
  for(const c of G.chains){
    const first=c.list[0],last=c.list.at(-1);
    let d=edge(c.from||first,last,0);
    if(c.into)d+=edge(last,c.into,1);
    if(d)stroke(G.L,d,c.color,!c.id)
  }
  const at=(x,y,o={})=>el('g',{...o,transform:`translate(${x},${y}) scale(${1/k},${1/Y})`},F),pad=Math.min(S*k*.45,24);
  if(!G.segs){G.segs=[];for(const ch of G.chains){let g;for(const n of ch.list){const d=n.localDay;if(!g||g.d!==d)G.segs.push(g={ch,d,list:[]});g.list.push(n)}}}
  const spans=[];
  G.segs.forEach((g,i)=>{const p=g.list[0],q=g.list.at(-1);if(q.x<a||p.x>b||p.y<top||p.y>bottom)return;const w=(q.x-p.x)*k+pad*2,here=g.list.includes(G.hd),c=g.ch;
    const o=at(p.x,p.y,{class:'seg'+(here?' tip':'')+(g.list.includes(sel)?' sel':''),style:`--c:${c.color}`,tabindex:0,role:'button','aria-label':`${dayName(g.d)}，${g.list.length} 个存档`});o.dataset.i=i;
    el('rect',{x:-pad,y:-16,width:w,height:32,fill:'transparent',stroke:'none'},o);
    el('rect',{class:'b',x:-pad,y:-10,width:w,height:20,rx:Math.min(4,w/2),'stroke-width':w<12?1.2:2},o);
    if(w>=20)el('text',{class:'cnt',x:w/2-pad,y:4.5},o,g.list.length);
    if(!g.ch.id)spans.push({g,x:(p.x+q.x)/2})});
  // 主线上方写日期，再上面写最后一次存档的说明；从新往旧排，挤不下就跳过
  let dl=1e9,tl=1e9;for(const{g,x}of spans.reverse()){const t=dayName(g.d),dw=width(t)*12/13+12,c=x*k;if(c+dw/2>dl)continue;dl=c-dw/2;const o=at(x,0);
    el('text',{class:'fd',y:-20},o,t);if(c+54>tl)continue;tl=c-54;const rows=wrap(g.list.at(-1).s,8,3);rows.forEach((r,i)=>el('text',{class:'ft',y:-40-(rows.length-1-i)*15},o,r))}
  const m=G.chains[0];if(m&&inside(m.list[0]))pill(at(m.list[0].x,0),-pad-12,0,`主线 ${m.name}`,m,true);
  const end={};G.chains.slice(1).filter(c=>inside(c.list[0])).sort((a,b)=>a.list[0].x-b.list[0].x).forEach(c=>{const x=c.list[0].x*k-pad,t=c.name+(G.hd?.ch===c?'　● 你在这里':'');
    if(x<(end[c.lane]??-1e9))return;end[c.lane]=x+width(t)*12/13+10;el('text',{class:'fn',x:-pad,y:24},at(c.list[0].x,c.list[0].y),t)});
  const fe={};for(const n of G.nodes){const f=G.flags.get(n.h);if(!f||!inside(n))continue;const x=n.x*k,l=n.ch.lane;if(x<(fe[l]??-1e9))continue;fe[l]=x+vs(f.join('、'))*12+34;flagText(at(n.x,n.y),0,l?-16:G.hd&&!G.hd.ch.id&&Math.abs(G.hd.x-n.x)*k<vs(f.join('、'))*6+60?44:27,f)}
  if(inside(G.hd)&&!G.hd.ch.id)el('text',{class:'fn',y:27,'text-anchor':'middle'},at(G.hd.x,0),'▲ 你在这里');
  if(G.ghost&&inside(G.hd)){const o=at(G.hd.x,G.hd.y,{class:'node ghost',tabindex:0,role:'button','aria-label':'把没存的改动存一版'}),x=pad+26;
    el('circle',{class:'c sm',cx:x,r:12},o);el('text',{class:'cnt wn',x,y:4.5},o,'+');
    el('text',{class:'fn wn',x:x+18,y:4},o,`${repo.dirty} 处没存`)}}
function openSeg(g){const w=graphWidth(),hh=size()[1],a=g.list[0],b=g.list.at(-1),n=b.x-a.x,k=Math.min(1,Math.max(FAR+.02,(w-260)/Math.max(n,1)));tip(null);
  fly({k,x:n*k>w-260?130-a.x*k:w/2-(a.x+b.x)/2*k,y:hh*.5-a.y*k})}
function tip(g,e){const t=$('tip');t.hidden=!g;if(!g)return;t.replaceChildren();h('b','',`${dayName(g.d)}　${g.list.length} 个存档`,t);
  g.list.slice(-8).reverse().forEach(n=>h('div','',n.s,t));if(g.list.length>8)h('div','k',`还有更早的 ${g.list.length-8} 个`,t);h('div','k','点一下放大看这一段',t);
  const r=$('stage').getBoundingClientRect(),x=e.clientX-r.left,y=e.clientY-r.top;
  t.style.left=Math.max(8,Math.min(x+14,r.width-t.offsetWidth-12))+'px';t.style.top=(y+20+t.offsetHeight>r.height?Math.max(8,y-t.offsetHeight-14):y+20)+'px'}

function where(n){return n.ch.id?`「${n.ch.name}」第 ${n.no} 个`:`主线第 ${n.no} 个`}
/* ---------- 仅定位，不改变分支和工作区 ---------- */
function gitBranchRows(r,graph){
  // 同一提交可以停着几条线；以实际引用为准，另保留已合入但分支名不在的路线。
  const rows=Object.entries(r.branches).map(([name,hash])=>{
    const n=graph.by.get(hash);
    return {name,hash,n,chain:n?.ch,main:name===r.main,current:name===r.head,ref:true}
  });
  rows.sort((a,b)=>Number(b.current)-Number(a.current)||Number(b.main)-Number(a.main)||
    (b.n?.i??-1)-(a.n?.i??-1)||a.name.localeCompare(b.name,'zh-CN',{numeric:true}));
  for(const c of graph.chains)if(!c.ref){
    const n=c.list.at(-1);
    rows.push({name:c.name,hash:n.h,n,chain:c,ref:false})
  }
  return rows;
}
function gitMatches(rows,query,limit=30){
  const words=query.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const hits=words.length?rows.filter(row=>{
    const s=[row.name,row.hash,row.main?'主线':'',row.current?'当前':'',row.ref?'':'历史'].join(' ').toLowerCase();
    return words.every(word=>s.includes(word))
  }):rows;
  return {visible:hits.slice(0,limit),total:hits.length}
}
function gitChoice(rows,path,last){
  if(path)return rows.find(r=>!r.demo&&r.path===path);
  return rows.find(r=>!r.demo&&r.path===last&&!r.error)||
    rows.find(r=>!r.demo&&r.path.split(/[\\/]/).at(-1)==='星屿便签')
}

const gitIcons={
  branch:'M6 4v12m0-2c0-6 12-2 12-8M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM21 5a3 3 0 1 1-6 0 3 3 0 0 1 6 0Z',
  folder:'M3 5h7l2.5 3H21v12H3ZM3 10h18',
  down:'m7 10 5 5 5-5',
  more:'M4 12h.1M12 12h.1M20 12h.1',
  add:'M6 4v12m0-2c0-5 8-2 8-6M9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM17 2v8m-4-4h8',
  safe:'m12 3 8 3v6q0 5-8 9-8-4-8-9V6Zm-4 9 3 3 5-5',
  file:'M12 4H4v16h6M21 20l-3-3m1-4a5 5 0 1 1-10 0 5 5 0 0 1 10 0Z',
  stored:'M5 12l5 5 9-10',
  fit:'M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5',
  latest:'m6 5 8 7-8 7m12-14v14',
  target:'M12 3v4m0 10v4M3 12h4m10 0h4M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0M12 12h.01',
  task:'M8 4h8v4H8Zm0 2H4v15h16V6h-4M8 14l3 3 5-6',
  undo:'M4 10h10a5 5 0 0 1 0 10H9M4 10l5-5M4 10l5 5'
};
function gitGlyph(key){
  const svg=el('svg',{class:'gp-icon',viewBox:'0 0 24 24','aria-hidden':'true'});
  el('path',{d:gitIcons[key],...(key==='more'?{'stroke-width':3.8}:{})},svg);
  return svg
}
function gitControl(parent,name,icon,fn,cls=''){
  const b=h('button','gp-btn '+cls,null,parent);b.type='button';b.title=name;b.setAttribute('aria-label',name);
  b.append(gitGlyph(icon));b.onclick=fn;return b
}
function locateGit(hash,branch=null){
  let n=G?.by.get(hash);
  if(!n){toast('当前历史中找不到这次存档，请重新检查。');return}
  if(n.ch.hide){saved('fold:'+repo.path,false);open(repo,true);n=G.by.get(hash)}
  pick(n,branch?{hash,branch}:null);go(n,Math.max(1,view.k))
}
function legend(){
  const trigger=$('gpBranches');
  trigger.replaceChildren(gitGlyph('branch'));
  refLabel.set(h('strong','',null,trigger),repo.head||'未在分支');
  const count=Object.keys(repo.branches).length;
  h('small','gp-count',count+' 条',trigger);
  trigger.append(gitGlyph('down'));
  trigger.title='当前分支 '+(repo.head||'无')+' · 主线 '+repo.main+' · '+count+' 条分支';
  trigger.setAttribute('aria-label','查找分支 · '+trigger.title);
}
function showBranches(_trigger,box){
  box.replaceChildren();box.setAttribute('aria-label','分支导航');
  const head=h('div','gp-head',null,box);
  h('strong','','分支定位',head);
  h('small','','点名称定位',head);
  const input=h('input','gp-filter',null,box);input.type='search';input.placeholder='搜索分支名或提交号';
  input.setAttribute('aria-label',input.placeholder);
  const body=h('div','gp-rows',null,box),rows=gitBranchRows(repo,G);
  body.id='gpBranchResults';input.setAttribute('aria-controls',body.id);
  input.title='上下键选择，回车只定位，不切换分支';
  const amount=h('small','gp-total','',head);amount.setAttribute('aria-live','polite');
  let matches=[],added=0,point=-1,more=null;
  const choices=[];
  function highlight(index,reveal=true){
    choices[point]?.classList.remove('gp-point');
    const option=choices[index];point=option?index:-1;
    if(!option){input.removeAttribute('aria-activedescendant');return}
    option.classList.add('gp-point');input.setAttribute('aria-activedescendant',option.id);
    if(reveal)option.scrollIntoView({block:'nearest'})
  }
  function appendBatch(){
    more?.remove();more=null;
    for(const row of matches.slice(added,added+30)){
      const {name,hash,n,chain,main,current,ref}=row;
      const wrap=h('div','gp-line',null,body);
      const locate=h('button','gp-locate',null,wrap);locate.type='button';
      locate.id='gpBranchOption'+added++;
      if(n)choices.push(locate);
      locate.title=name+' · '+hash+'\n'+(n?.s||'存档未载入');
      locate.setAttribute('aria-label','定位 '+name);locate.disabled=!n;
      const dot=h('i','',null,locate);dot.style.setProperty('--c',chain?.color||'var(--soft)');
      const text=h('span','gp-caption',null,locate);h('strong','',name,text);
      const detail=main?'主线':!ref?'历史路线':chain?.hide?'已收起':chain?.into||chain?.via?'已合入':chain?.from?'从 '+where(chain.from)+' 接出':n?.ch.name!==name?'与 '+n?.ch.name+' 共用节点':'独立起点';
      h('small','',detail+' · '+hash.slice(0,8),text);
      locate.onclick=()=>{closeGitPopup(true);locateGit(hash,ref?name:null)};
      if(current){h('span','gp-tag','当前',wrap);locate.setAttribute('aria-current','true')}
      else if(ref&&n&&!repo.busy&&!repo.error){
        const other=repos.find(r=>!r.demo&&r.path!==repo.path&&r.head===name);
        const action=h('button','gp-use',other?'打开工作树':'切换',wrap);
        action.type='button';action.disabled=!!working;
        action.title=other?'查看现有工作树，不切换本目录的分支':('在当前工作树切换到 '+name+'，需确认');
        action.setAttribute('aria-label',action.textContent+' '+name);
        action.onclick=()=>{closeGitPopup();if(other)gitPane.open(other.path);else askSwitch(name)}
      }
    }
    if(added<matches.length){
      more=h('button','gp-extra','再显示 '+Math.min(30,matches.length-added)+' 项',body);more.type='button';
      more.onclick=()=>{
        const index=choices.length;appendBatch();
        if(choices[index]){highlight(index);choices[index].focus({preventScroll:true})}
        else (more||input).focus()
      }
    }
  }
  function render(){
    matches=gitMatches(rows,input.value,rows.length).visible;
    amount.textContent=matches.length+' 项';body.replaceChildren();
    more=null;added=0;choices.length=0;point=-1;
    if(!matches.length)h('p','gp-empty','没有匹配的分支',body);
    else appendBatch();
    body.scrollTop=0;highlight(0,false)
  }
  input.oninput=e=>{if(!e?.isComposing)render()};
  input.addEventListener('compositionend',render);
  function move(e){
    if(e.isComposing||e.keyCode===229||e.altKey||e.metaKey||e.ctrlKey||e.shiftKey)return;
    if(e.key==='Enter'&&e.target===input){
      e.preventDefault();choices[point]?.click();return
    }
    if(!['ArrowDown','ArrowUp'].includes(e.key))return;
    const index=e.target===input?point:choices.indexOf(e.target);
    if(e.target!==input&&index<0)return;
    e.preventDefault();
    const next=index+(e.key==='ArrowDown'?1:-1);
    if(next>=choices.length&&more)appendBatch();
    highlight(Math.max(0,Math.min(next,choices.length-1)));
    if(e.target!==input)choices[point]?.focus({preventScroll:true})
  }
  input.onkeydown=body.onkeydown=move;
  if(G.foldable){
    const b=h('button','gp-extra',(folded()?'展开':'收起')+'已合并的 '+G.foldable+' 条线',box);b.type='button';
    b.onclick=()=>{closeGitPopup(true);saved('fold:'+repo.path,!folded());open(repo,true);newest(0)}
  }
  render();
}

const folded=()=>!!saved('fold:'+repo.path);

/* 一帧最多画一次；镜头移动时缓一下，不硬跳 */
let raf=0,flying=0,gitOverview=null;
function hideOverview(){
  if(!gitOverview)return;
  gitOverview=null;tip(null);
  $('gpOverview').hidden=true;$('gitWorkspace').classList.remove('gp-full');
  $('bOut').disabled=false;$('bAll').title='适应窗口';$('bAll').setAttribute('aria-label','适应窗口');
  $('gpTrace').removeAttribute('d');
  st.removeAttribute('tabindex');st.removeAttribute('aria-label');
  const canvas=$('gpOverview').querySelector('canvas');
  canvas.width=canvas.height=1
}
function showOverview(focus=false){
  if(!G?.nodes.length){hideOverview();return}
  const previous=gitOverview?.highlight?.h;
  stopFly();tip(null);
  const total=G.nodes.length,branches=Object.keys(repo.branches).length;
  const width=graphWidth(),height=size()[1];
  const container=$('gpOverview'),style=getComputedStyle(st);
  const colors=COLORS.map((_,i)=>style.getPropertyValue('--git-'+i).trim());
  const read=key=>style.getPropertyValue(key).trim();
  const title=(G.all.length===total?'':'已展开 ')+total.toLocaleString('zh-CN')+' 次存档 · '+branches.toLocaleString('zh-CN')+' 条分支';
  gitOverview=historyOverview.frame(G,width,height,L);
  container.style.width=width+'px';container.hidden=false;
  $('gitWorkspace').classList.add('gp-full');$('gpTotal').textContent=title;
  $('gpLocator').hidden=true;$('gpTrace').removeAttribute('d');$('gpScale').textContent='全图';
  $('bOut').disabled=true;$('bAll').title='返回原视野 · Esc';$('bAll').setAttribute('aria-label','返回原视野');
  st.tabIndex=0;st.setAttribute('aria-label',title+'。方向键定位，回车放大，Esc 返回');
  historyOverview.render(container.querySelector('canvas'),G,gitOverview,
    {lanes:colors,accent:read('--main'),muted:read('--soft'),fg:read('--ink'),panel:read('--panel')},sel,devicePixelRatio);
  const previousNode=G.by.get(previous);
  if(previousNode&&!previousNode.ch.hide)overviewHint(previousNode);
  if(focus)st.focus({preventScroll:true})
}
function overviewPoint(e){
  const box=st.getBoundingClientRect();
  return historyOverview.nearest(G,gitOverview,e.clientX-box.left,e.clientY-box.top)
}
function overviewHint(n){
  const o=gitOverview;if(!o||o.highlight===n)return;
  o.highlight=n;
  const label=$('tip'),marker=$('gpLocator');
  label.hidden=marker.hidden=!n;
  const trace=$('gpTrace');
  if(!n){trace.removeAttribute('d');return}
  trace.setAttribute('d',historyOverview.trace(G,o,n));trace.setAttribute('stroke',n.ch.color);
  const x=o.x+n.x*o.k,y=o.y+n.y*o.ky;
  marker.style.left=x+'px';marker.style.top=y+'px';
  label.replaceChildren();h('strong','',n.s||'未填写说明',label);
  h('div','k',n.ch.name+' · '+n.h.slice(0,8)+' · '+commitLocalTime(n.d),label);
  label.style.left=Math.max(8,Math.min(x+14,o.width-label.offsetWidth-10))+'px';
  label.style.top=Math.max(8,y+label.offsetHeight>o.height-82?y-15-label.offsetHeight:y+14)+'px'
}
function openOverviewPoint(n){
  if(!gitOverview||!n)return;
  locateInView(n)
}
function apply(){raf||=requestAnimationFrame(()=>{raf=0;paint()})}
function paint(){if(!G||!gitActive())return;
  if(gitOverview){showOverview();return}
  const value=Math.round(view.k*100)+'%';if($('gpScale').textContent!==value)$('gpScale').textContent=value;
  const{x,y,k}=view,w=$('world'),far=k<FAR,[sw]=size();w.setAttribute('transform',`translate(${x},${y}) scale(${k},${ky()})`);
  w.classList.toggle('far',far);w.classList.toggle('git-dense',!far&&k<.84);
  if(G){
    const a=-x/k,b=(sw-x)/k,m=(b-a)*.75;
    const top=-y/ky(),bottom=(size()[1]-y)/ky(),pad=Math.max(260,(bottom-top)*.55);
    const f=far?G.fwin:G.win;
    const redraw=!f||a<f[0]||b>f[1]||top-150<f[2]||bottom+150>f[3];
    if(far){if(redraw||G.fk!==k)drawFar(a-m,b+m,top-pad,bottom+pad)}
    else if(redraw||G.dense!==(k<.84))drawNear(a-m-S,b+m+S,top-pad,bottom+pad)
  }
  if(!far)tip(null);
  const v=$('mapv'),geo=$('map')._geometry;
  if(geo){
    const rect=mapViewport(geo,view,sw,size()[1]);
    v.style.transform='translate('+rect.x+'px,'+rect.y+'px)';
    v.style.width=rect.w+'px';v.style.height=rect.h+'px'
  }
}
let box=[1,1],destination=null;const size=()=>box;
const historyArea=()=>({width:graphWidth(),height:size()[1]});
// 缩窗时保留正在读的节点。用户已经拖到别处时，保留中心对应的图上位置。
function resizedHistory(pose,before,after,anchor){
  const {width:w,height:h}=after,{k}=pose;
  let dx=(w-before.width)/2,dy=(h-before.height)/2;
  if(anchor){
    const x=anchor.x*k+pose.x,y=anchor.y*ky(k)+pose.y;
    if(x>=0&&x<=before.width&&y>=0&&y<=before.height){
      const mx=Math.min(86*k,w*.33),top=Math.min(Math.max(82,136*k),h*.4);
      const bottom=Math.min(94*k+64,h*.45);
      dx=Math.min(w-mx,Math.max(mx,w*x/before.width))-x;
      dy=Math.min(h-bottom,Math.max(top,h*y/before.height))-y
    }
  }
  return {...pose,x:pose.x+dx,y:pose.y+dy}
}
function adaptHistory(before){
  if(!G)return;
  const after=G.area=historyArea();
  if(!before||before.width<=0||before.height<=0||after.width<=0||after.height<=0||
    before.width===after.width&&before.height===after.height)return;
  const pose=destination||view;
  stopFly();
  if(!gitOverview&&pose.frame==='start'&&!sel&&!spot){firstView();return}
  if(!gitOverview&&pose.frame==='fit'){
    const {width,height}=after,target=fitHistory(width,height,G);
    if(!historyOverview.needed(G,target,width,height,ky(target.k),L)){
      view={...target,frame:'fit'};return
    }
    showOverview()
  }
  view=resizedHistory(pose,before,after,sel||G.hd);
  if(dr){dr.vx+=view.x-pose.x;dr.vy+=view.y-pose.y}
}
function measure(){
  const r=$('stage').getBoundingClientRect();
  if(!r.width||!r.height)return;
  box=[r.width,r.height];adaptHistory(G?.area)
}
function stopFly(){cancelAnimationFrame(flying);flying=0;destination=null}
function fly(to,ms=250){if(gitOverview){hideOverview();ms=0}stopFly();to.x=Math.round(to.x);to.y=Math.round(to.y);if(!gitMotion()||!ms){view=to;apply();return}
  destination=to;
  const w=graphWidth(),hh=size()[1],mid=v=>[(w/2-v.x)/v.k,(hh/2-v.y)/ky(v.k)],a={...view},[ax,ay]=mid(a),[bx,by]=mid(to),t0=performance.now(),q=to.k/a.k,far=Math.abs(q-1)>.01;
  const f=t=>{const p=Math.min(1,Math.max(0,(t-t0)/ms)),e=1-(1-p)**4,k=a.k*q**e,z=far?(k-a.k)/(to.k-a.k)*(to.k/k):e; // 放大缩小时让画面中心走直线
    if(p>=1||!gitMotion()){flying=0;destination=null;view=to;paint();return}
    view={k,x:w/2-(ax+(bx-ax)*z)*k,y:hh/2-(ay+(by-ay)*z)*ky(k)};paint();flying=requestAnimationFrame(f)};flying=requestAnimationFrame(f)}
function graphWidth(){
  const [w]=size(),panel=$('info');
  return panel.hidden||panel.offsetWidth>=w?w:w-panel.offsetWidth
}
function focusX(n,k,available=graphWidth()){
  if(n===G.hd&&G.ghost&&available>(S+145)*k)return Math.min(available/2,available-(S+57)*k);
  return available/2
}
function go(n,k=view.k){
  const [,height]=size();
  fly({k,x:focusX(n,k)-n.x*k,y:(height-40)/2-n.y*ky(k)})
}
// 给文字、旗标和底部缩放工具留边。普通项目初次打开同时看到主线、支线和当前版本。
function fitHistory(width,height,graph){
  const top=181,bottom=99,left=Math.max(90,-graph.minx),right=251,room=Math.max(1,height-79);
  const rows=Math.max(0,graph.rows-1)*L;
  const k=Math.min(1.06,(width-38)/(graph.w+left+right),room/(rows+top+bottom));
  if(k>=FAR)return {k,x:(width-(graph.w+right-left)*k)/2,y:(room-(rows+bottom-top)*k)/2};
  const margin=Math.min(330,width*.38);
  const f=Math.max(.02,Math.min(FAR-.01,(width-margin)/Math.max(graph.w,1),Math.max(.02,(room-110)/Math.max(rows,1))));
  return {k:f,x:Math.max(margin*.4,(width-graph.w*f)/2),y:Math.max(66,(room-rows*ky(f))/2)}
}
function firstView(){
  if(!G.nodes.length)return apply();
  const [w,hh]=size(),fit=fitHistory(w,hh,G);
  if((fit.k>=FAR||G.nodes.length<=18&&G.rows<=9)&&!historyOverview.needed(G,fit,w,hh,ky(fit.k),L))return fly({...fit,frame:'start'},0);
  const n=G.hd||G.nodes.at(-1);
  const tail=G.ghost?S+76:148;
  const pinX=Math.max(w*.45,Math.min(w*.77,w-tail,w*.51+Math.max(0,n.x-G.w*.66)));
  const room=Math.max(0,Math.floor((hh-181-152)/L));
  const below=Math.min(room,Math.max(0,G.rows-1-n.ch.lane));
  const pinY=Math.min(hh*.49,Math.max(181,(hh+24-below*L)/2));
  fly({k:1,x:pinX-n.x,y:pinY-n.y,frame:'start'},0)
}
function newest(ms){
  if(!G.nodes.length)return;
  const n=G.nodes.at(-1);
  fly({k:1,x:focusX(n,1)-n.x,y:(size()[1]-40)/2-n.y},ms)
}
function locateInView(n){
  if(!n)return;
  if(!$('info').hidden&&sel!==n)pick(n);
  go(n,1)
}
function all(){
  if(!G.nodes.length)return;
  if(gitOverview){hideOverview();apply();return}
  const w=graphWidth(),height=size()[1],target=fitHistory(w,height,G);
  if(historyOverview.needed(G,target,w,height,ky(target.k),L))return showOverview(true);
  fly({...target,frame:'fit'})
}
function zoom(f,cx,cy){
  if(!G?.nodes.length)return;
  if(gitOverview){if(f>=1)openOverviewPoint(gitOverview.highlight||sel||G.hd||G.nodes.at(-1));return}
  stopFly();
  if(cx==null||cy==null){
    const width=graphWidth(),height=size()[1];
    const sx=sel&&sel.x*view.k+view.x,sy=sel&&sel.y*ky()+view.y;
    if(sel&&sx>=0&&sx<=width&&sy>=0&&sy<=height-50){cx=sx;cy=sy}
    else{cx=width/2;cy=(height-40)/2}
  }
  const k=Math.min(2.5,Math.max(.02,view.k*f)),q=k/view.k,qy=ky(k)/ky();
  view={k,x:cx-(cx-view.x)*q,y:cy-(cy-view.y)*qy};apply()
}

/* 小地图的线只在换项目时画一次，移动画面只挪那个框 */
function mapViewport(geo,pose,width,height){
  const {sx,sy,oy}=geo,{k,x,y}=pose;
  const w=Math.min(212,Math.max(9,width*sx/k)),h=Math.min(56,Math.max(10,height*sy/L/ky(k)));
  const mx=13+(width/2-x)*sx/k,my=oy+1+(height/2-y)*sy/L/ky(k);
  return {x:Math.max(4,Math.min(216-w,mx-w/2)),y:Math.max(4,Math.min(60-h,my-h/2)),w,h}
}
function mini(){
  const c=$('map');c._sx=0;c._geometry=null;
  if(!gitActive()||document.documentElement.dataset.map==='hide'||!G?.nodes.length)return;
  const W=218,H=62,dp=devicePixelRatio||1;c.width=W*dp;c.height=H*dp;
  const x=c.getContext('2d'),css=getComputedStyle(c);
  const palette=COLORS.map((_,i)=>css.getPropertyValue('--git-'+i).trim());
  x.scale(dp,dp);
  const sx=(W-24)/Math.max(G.w,1),sy=Math.min(14,(H-24)/Math.max(G.rows-1,1)),oy=H/2-(G.rows-1)*sy/2;
  for(const ch of G.chains){x.strokeStyle=palette[ch.ci];x.lineWidth=ch.id?1.5:2.5;x.lineCap='round';x.beginPath();const y=oy+ch.lane*sy;
    if(ch.from)x.moveTo(12+ch.from.x*sx,oy+ch.from.ch.lane*sy);else x.moveTo(12+ch.list[0].x*sx,y);
    x.lineTo(12+ch.list[0].x*sx,y);x.lineTo(12+ch.list.at(-1).x*sx+1,y);if(ch.into)x.lineTo(12+ch.into.x*sx,oy+ch.into.ch.lane*sy);x.stroke()}
  if(G.hd){
    x.fillStyle=palette[G.hd.ch.ci];x.strokeStyle='#fff';x.lineWidth=1.4;x.beginPath();
    x.arc(12+G.hd.x*sx,oy+G.hd.ch.lane*sy,3.5,0,Math.PI*2);x.fill();x.stroke()
  }
  c._sx=sx;c._geometry={sx,sy,oy}
}
function mapPoint(geo,u,v,nodes){
  let near=null,dist=Infinity;
  for(const n of nodes){
    const error=(12+n.x*geo.sx-u)**2+(geo.oy+n.ch.lane*geo.sy-v)**2;
    if(error<dist){near=n;dist=error}
  }
  return near
}
function moveMap(event,animate){
  const c=$('map'),geo=c._geometry;
  if(!geo||!G?.nodes.length)return;
  const rect=c.getBoundingClientRect();
  const u=event.clientX-rect.left-1,v=event.clientY-rect.top-1;
  const n=mapPoint(geo,u,v,G.nodes);
  const width=graphWidth(),half=width*.36;
  const px=Math.max(n.x*view.k-half,Math.min(n.x*view.k+half,(u-12)*view.k/geo.sx));
  fly({k:view.k,x:width/2-px,y:(size()[1]-40)/2-n.y*ky()},animate?180:0)
}
// 偏好面板会批量写入属性，只有变更小地图或配色时才更新一次位图。
new MutationObserver(changes=>{
  if(changes.some(c=>c.oldValue!==c.target.getAttribute(c.attributeName))){mini();if($('map')._sx)apply()}
}).observe(document.documentElement,{attributes:true,attributeOldValue:true,attributeFilter:['data-map','data-accent']});

/* ---------- 节点详情 ---------- */
let repos=[],working=false;
// 失联占位不代表真实工作树，不可用作操作目标。
const DEMO=Object.freeze({path:'',demo:true});

function reach(sha){const seen=new Set(),q=[sha];while(q.length){const s=q.pop(),n=G.by.get(s);if(!n||seen.has(s))continue;seen.add(s);q.push(...n.p)}return seen}
function btn(text,fn,parent,cls=''){const b=h('button','btn '+cls,text,parent);b.type='button';b.disabled=!!working;b.onclick=fn;return b}

function commitDescription(body,authors){
  const names=new Set(authors.map(a=>aiName(a).trim().toLowerCase()));
  const lines=(body||'').trimEnd().split(/\r?\n/);
  while(lines.length){
    const by=/^\s*AI:\s*(.+?)\s*$/i.exec(lines.at(-1));
    if(!by||!names.has(by[1].toLowerCase()))break;
    lines.pop()
  }
  return lines.join('\n').trim()
}
function gitDetailState(){
  const panel=$('info');
  if(!sel||panel.hidden)return null;
  const group=panel.querySelector('.gp-ops');
  return {hash:sel.h,branch:panel.dataset.branch||null,expanded:!!group?.open,offset:panel.scrollTop}
}
function refChoice(branches,hash,requested,head,main){
  const refs=Object.keys(branches).filter(name=>branches[name]===hash);
  if(requested)return {refs,choice:refs.includes(requested)?requested:'',missing:!refs.includes(requested)};
  return {refs,choice:refs.includes(head)?head:refs.includes(main)?main:refs[0]||'',missing:false}
}
function pick(n,detail=sel&&sel===n?gitDetailState():null){
  spot=null;sel?.g?.classList.remove('sel');sel=n;
  if(gitOverview)apply();
  const panel=$('info');
  panel.hidden=!n;
  if(G)G.area=historyArea();
  if(!n)return;
  n.g?.classList.add('sel');
  if(detail?.hash!==n.h)detail=null;
  const selection=refChoice(repo.branches,n.h,detail?.branch,repo.head,repo.main);
  panel.replaceChildren();panel.scrollTop=0;panel.dataset.branch=detail?.branch||selection.choice;
  const meta=h('div','gp-kicker',null,panel);
  closeX(meta);
  meta.append(gitGlyph('branch'));
  const branchLabel=h('span','gp-branch-label',null,meta);
  const badge=h('span','gp-now',null,meta);
  function showReference(branch){
    const name=branch||n.ch.name;
    if(branch)panel.dataset.branch=branch;
    refLabel.set(branchLabel,name===repo.main?'主线 '+name:name);
    branchLabel.title=branch?n.h.slice(0,10)+' · '+branch:where(n);
    badge.hidden=n!==G.hd;
    badge.textContent=branch&&branch!==repo.head?'与当前同版':'当前版本'
  }
  showReference(selection.choice);
  h('h2','gp-subject',n.s||'未填写说明',panel);
  const attrs=h('div','gp-identity',null,panel);
  const authors=n.ai||[];
  for(const name of authors){
    const by=h('span','gp-by',null,attrs);face(name,by);h('span','',aiName(name),by);
  }
  if(!authors.length)h('span','gp-by','未署名',attrs);
  const time=h('time','',commitLocalTime(n.d)||'时间待核对',attrs);
  time.dateTime=n.d;time.title='本机时间，原始记录 '+n.d;
  const hash=h('code','gp-hash',n.h.slice(0,10),attrs);hash.title=n.h;
  const fl=G.flags.get(n.h);
  if(fl?.length){
    const w=h('div','chips',null,panel);
    for(const flag of fl){
      const tag=h('span','chip','⚑ '+flag,w);
      if(!repo.demo&&!repo.busy&&!repo.error){
        const x=h('button','','✕',tag);x.type='button';x.setAttribute('aria-label','拿掉小旗 '+flag);
        x.onclick=()=>askUnflag(flag)
      }
    }
  }
  const description=commitDescription(n.b,authors);
  if(description)h('p','gp-description',description,panel);
  if(selection.missing){
    h('p','gp-moved','原先查看的分支已不再指向这次存档。请核对位置，重新选择分支。',panel)
  }
  for(const parent of n.p.slice(1)){
    const other=G.by.get(parent);
    h('p','gp-parent','合并自 '+(other?other.ch.name+' · ':'')+parent.slice(0,8),panel)
  }
  if(!repo.demo&&!repo.busy&&!repo.error){
    const group=h('details','gp-ops',null,panel);
    const header=h('summary','',null,group);
    h('span','','版本操作',header);
    if(selection.refs.length>1)h('small','',selection.refs.length+' 条分支',header);
    header.append(gitGlyph('down'));
    group.ontoggle=()=>{
      if(group.open&&group.isConnected&&sel===n&&!group.querySelector('.acts')){
        actions(n,h('div','acts',null,group),selection,branch=>{
          panel.querySelector('.gp-moved')?.remove();showReference(branch)
        })
      }
    }
    if(detail?.expanded&&!selection.missing){group.open=true;group.ontoggle()}
  }
  if(n.n)fileList(panel,n);
  else h('p','gp-empty-files','没有记录到文件改动。',panel)
  if(detail?.offset)panel.scrollTop=detail.offset;
}

/* ---------- 看一个文件改了什么 ---------- */
const big=$('look'),PIC=/\.(png|jpe?g|gif|webp|bmp|ico|avif)$/i;let urls=[];
big.onclose=()=>{urls.forEach(u=>URL.revokeObjectURL(u));urls=[];big.replaceChildren()};
big.onclick=e=>{if(e.target===big)big.close()};
/* 给了 base 就是比较两版（合并前预览用），这时候没有历史和拿回 */
async function look(file,kind,rev='',base=''){const at=repo.path;big.replaceChildren();
  const hd=h('div','lh',null,big),t=h('div','',null,hd);h('h2','',file.split('/').pop(),t);h('small','',`${kind}　${file}`,t);
  const tl=h('div','tl',null,hd);
  if(!base){const d=kind==='删除';go2('这个文件的历史',async()=>story(file,d&&!!rev&&!(await call('files',{path:at}).catch(()=>({now:[file]}))).now.includes(file)),tl);
    if(rev)go2(d?'拿回删掉前的内容':'拿回这一版',()=>askTake(file,rev,d,d?'删掉之前':'这一版'),tl);else if(kind!=='新增'&&G.hd)go2('换回上次存档的样子',()=>askTake(file,G.hd.h,false,'上次存档时'),tl)}
  go2('关闭',()=>big.close(),tl);const b=h('div','lb','正在读…',big);if(!big.open)big.showModal();
  try{PIC.test(file)?await pics(b,at,file,kind,rev,base):await words(b,at,file,rev,base)}catch(e){b.replaceChildren();h('p','k',String(e),b)}}
async function pics(b,path,file,kind,rev,base=''){const [old,now]=await Promise.all([true,false].map(before=>call('blob',{path,file,rev:before&&base||rev,before:before&&!base})));b.replaceChildren();const box=h('div','pics',null,b);
  for(const[name,d]of[['改之前',old],['改之后',now]]){const f=h('figure','',null,box),c=h('figcaption','',name,f);
    if(!d.byteLength){h('p','k',name==='改之前'?'这是新加的图片':'这张图片被删掉了',f);continue}
    const u=URL.createObjectURL(new Blob([d],{type:/\.svg$/i.test(file)?'image/svg+xml':''}));urls.push(u);const i=h('img','',null,f);i.alt=name;
    i.onload=()=>{c.textContent=`${name}　${i.naturalWidth}×${i.naturalHeight}，${fmt(d.byteLength)}`;const s=Math.floor(Math.min(420/i.naturalWidth,420/i.naturalHeight));if(s>1){i.style.width=i.naturalWidth*s+'px';i.style.imageRendering='pixelated'}};
    i.onerror=()=>{i.remove();h('p','k','这张图片显示不出来',f)};i.src=u}}
function decode(u){try{return new TextDecoder('utf-8',{fatal:true}).decode(u)}catch{return new TextDecoder('gb18030').decode(u)}}
async function words(b,path,file,rev,base=''){const raw=new Uint8Array(await call('diff',{path,file,rev,base})),mode=String.fromCharCode(raw[0]);b.replaceChildren();
  if(mode==='B'){h('p','k','这不是文字文件，没法一行行比较。',b);return}
  let end=raw.length,part=false;if(raw[end-1]===0){end--;part=true}
  let ls=decode(raw.subarray(1,end)).split('\n');if(ls.at(-1)==='')ls.pop();ls=ls.map(l=>l.replace(/\r$/,''));
  if(mode==='N')ls=['@@',...ls.map(l=>'+'+l)];else{const i=ls.findIndex(l=>l.startsWith('@@'));ls=i<0?[]:ls.slice(i)}
  if(!ls.length){h('p','k',raw.length<2||mode==='N'?'这是一个空文件。':'文字内容没有变化。',b);return}
  if(ls.length>3000){ls.length=3000;part=true}
  const add=ls.filter(l=>l[0]==='+').length,del=ls.filter(l=>l[0]==='-').length,sum=h('p','sum',null,b);
  h('ins','',`加了 ${add} 行`,sum);if(del)h('del','',`删了 ${del} 行`,sum);
  const box=h('div','diff',null,b);let i=0,first=true;
  const row=(cls,bits)=>{const r=h('div',cls,null,box);bits.forEach(([s,on])=>on?h('mark','',s,r):r.append(s));if(!r.textContent)r.textContent=' '};
  while(i<ls.length){const c=ls[i][0];
    if(ls[i].startsWith('@@')){if(!first)h('div','gap','⋯ 中间没有变化 ⋯',box);first=false;i++;continue}
    if(c==='\\'){i++;continue}
    if(c!=='-'&&c!=='+'){row('',[[ls[i++].slice(1),0]]);continue}
    const d=[],a=[];for(;i<ls.length&&/^[-+\\]/.test(ls[i]);i++)if(ls[i][0]!=='\\')(ls[i][0]==='-'?d:a).push(ls[i].slice(1));
    const pair=d.map((o,j)=>j<a.length?compare(o,a[j]):null);
    d.forEach((o,j)=>row('del',pair[j]?pair[j][0]:[[o,0]]));a.forEach((o,j)=>row('add',pair[j]?pair[j][1]:[[o,0]]))}
  if(part)h('p','k','内容太长，后面的没有显示。',b)}
/* 两行之间具体改了哪些字；差太多就整行算改了 */
function compare(a,b){const cut=s=>s.match(/[A-Za-z0-9_]+|\s+|[^]/gu)||[],A=cut(a),B=cut(b);let s=0,e=0;
  while(s<A.length&&s<B.length&&A[s]===B[s])s++;while(e<A.length-s&&e<B.length-s&&A.at(-1-e)===B.at(-1-e))e++;
  const x=A.slice(s,A.length-e),y=B.slice(s,B.length-e),n=x.length,m=y.length,ka=new Set,kb=new Set;
  if(n*m&&n*m<4e5){const t=Array.from({length:n+1},()=>new Uint16Array(m+1));
    for(let i=n-1;i>=0;i--)for(let j=m-1;j>=0;j--)t[i][j]=x[i]===y[j]?t[i+1][j+1]+1:Math.max(t[i+1][j],t[i][j+1]);
    for(let i=0,j=0;i<n&&j<m;)if(x[i]===y[j]){ka.add(i++);kb.add(j++)}else t[i+1][j]>=t[i][j+1]?i++:j++}
  if((s+e+ka.size)*2<Math.max(A.length,B.length)*.6)return null;
  const out=(T,k,len)=>{const r=[];T.forEach((c,i)=>{const on=i>=s&&i<s+len&&!k.has(i-s)?1:0;r.length&&r.at(-1)[1]===on?r.at(-1)[0]+=c:r.push([c,on])});return r};
  return[out(A,ka,n),out(B,kb,m)]}

/* 这个节点上能做的事 */
function actions(n,box,selection,showReference){
  const main=repo.main,here=selection.refs;
  if(here.length){
    const branch=selection.choice;
    let select;
    if(here.length>1||selection.missing){
      const label=h('label','gp-ref-label','操作分支',box);
      select=h('select','gp-ref',null,label);select.setAttribute('aria-label','选择要操作的分支');
      if(selection.missing){
        const stale=h('option','','请重新选择分支',select);stale.value='';stale.disabled=true
      }
      const labels=refLabel.choices(here);
      for(const [i,b] of here.entries()){
        const option=h('option','',b,select);
        option.value=option.title=b;option.label=labels[i];option.setAttribute('aria-label',b)
      }
      select.value=branch;select.title=branch;
      select.onchange=()=>{if(here.includes(select.value)){select.title=select.value;showReference(select.value);update(select.value)}}
    }
    // 多个分支引用同一存档时，只展示当前选中的操作，避免为每个别名遍历历史。
    const controls=h('div','gp-ref-actions',null,box);
    function update(b){
      controls.replaceChildren();
      if(!b||!here.includes(b))return;
      const other=repos.find(r=>!r.demo&&r.path!==repo.path&&r.head===b);
      if(other)btn('打开工作树「'+other.name+'」',()=>gitPane.open(other.path),controls);
      else if(b!==repo.head)btn('切换到「'+b+'」',()=>askSwitch(b),controls);
      if(b!==main){
        const mt=repo.branches[main];
        if(!reach(mt).has(n.h))btn('把「'+b+'」合进主线',()=>askMerge(b,main),controls,'go');
        if(!reach(n.h).has(mt))btn('把主线的新内容同步到「'+b+'」',()=>askMerge(main,b),controls)
      }
    }
    update(branch)
  }
  btn('从这里开一条支线',()=>askBranch(n),box);
  if(n!==G.hd&&repo.head)btn('回到这一版',()=>askRestore(n),box);
  const r=h('div','pair',null,box);btn('打开临时副本',()=>peek(n.h),r);btn('添加小旗',()=>askFlag(n),r)}

/* ---------- 弹窗 ---------- */
const dlg=$('dlg');
function ask({title,text,ok,done,build,ready,host:dlg=$('dlg')}){
  if(!gitActive())return Promise.resolve(null);
  return new Promise(res=>{
  dlg.left?.(null);dlg.left=res; // 上一个还开着就被顶掉的，也给个答复
  dlg.replaceChildren();const f=h('form','',null,dlg);h('h2','',title,f);if(text)h('p','',text,f);
  const get=build?build(f):()=>true,row=h('div','row',null,f);
  if(ok){const c=h('button','btn','取消',row);c.type='button';c.onclick=()=>dlg.close()}
  const go=h('button',done?'btn':'btn go',ok||done||'知道了',row);go.type='submit';
  const chk=()=>{if(ready)go.disabled=!ready()};f.addEventListener('input',chk);chk();
  let out=null;f.onsubmit=e=>{e.preventDefault();if(go.disabled)return;out=get?get():true;dlg.close()}; // 只看不填的弹窗没有 get
  dlg.onclose=()=>{dlg.left=null;res(out)};if(!dlg.open)dlg.showModal()})}
let tt;function toast(s,stay){const t=$('toast');t.textContent=s;t.hidden=false;t.removeAttribute('popover');if(document.querySelector('dialog[open]')){t.popover='manual';t.showPopover()} // 开着弹窗时浮到最上面，不被压住
  clearTimeout(tt);if(!stay)tt=setTimeout(()=>t.hidden=true,4200)}
/* 弹窗都关了，提示条回到原来的位置，别压着操作条 */
addEventListener('close',()=>{if(!document.querySelector('dialog[open]'))$('toast').removeAttribute('popover')},true);

async function doing(cmd,args,stay){ // stay：做完后画面不挪
  if(working||!gitActive()||!repo)return false;if(repo.error){toast('项目状态读取失败，请先重新检查');return false}working={commit:'正在存档',create_branch:'正在开支线',switch:'正在切换',merge:'正在合并',restore:'正在回到这一版',take:'正在拿回来',flag:'正在插旗',unflag:'正在拿掉'}[cmd];bar();if(sel)pick(sel);
  const at=repo,was={before:cmd==='merge'?repo.branches[args.target]:repo.head_sha,back:repo.head,merge:cmd==='merge',name:cmd==='merge'?'撤销刚才的合并':'撤销刚才的回到旧版'};let msg,err;
  try{msg=await call(cmd,{path:at.path,refs:at.refs,...args})}catch(e){err=String(e)}
  try{await reload(at.path)}catch(e){err||=String(e)}
  working=false;bar();if(sel)pick(sel); // 刷新完再让按钮恢复可点
  if(err){await ask({title:'请检查操作结果',text:err});return false}
  if(cmd==='merge'||cmd==='restore'){const r=repos.find(r=>r.path===at.path);if(r&&was.back)undos.set(at.path,{...was,at:r.head_sha,head:r.head});bar()}
  toast(msg);if(!stay&&repo.path===at.path&&G.hd)go(G.hd,Math.max(view.k,.62));return true}

const fmt=b=>b<1024?`${b} B`:b<1048576?`${(b/1024).toFixed(0)} KB`:b<1073741824?`${(b/1048576).toFixed(1)} MB`:`${(b/1073741824).toFixed(1)} GB`;
const MANY=30; // 新文件多于这个数，就不默认勾上
/* 按文件夹归类的勾选清单。items: {path,kind,size,warn,blocked,on} */
function tree(box,title,items,open,changed){const syncs=[];
  const dir=(name)=>({name,dirs:new Map,files:[],all:[]}),root=dir(title);
  for(const c of items){const ps=c.path.replace(/\/$/,'').split('/');let d=root;d.all.push(c);
    for(const p of ps.slice(0,-1)){if(!d.dirs.has(p))d.dirs.set(p,dir(p));d=d.dirs.get(p);d.all.push(c)}d.files.push(c)}
  const line=(at,px)=>{const r=h('div','r',null,at);r.style.paddingLeft=px+'px';return r};
  const file=(c,at,lv)=>{const r=line(at,36+lv*20),i=h('input','',null,r),name=c.path.split('/').filter(Boolean).pop();i.type='checkbox';i.disabled=c.blocked;i.setAttribute('aria-label',c.path);
    i.onchange=()=>{c.on=i.checked;changed()};syncs.push(()=>i.checked=c.on);h('small','',c.kind,r);
    if(c.blocked)h('span','n',name,r);else{const a=h('button','n link',name,r);a.type='button';a.title='看看改了什么';a.onclick=()=>look(c.path,c.kind)}
    h('small','z',c.blocked?'':fmt(c.size),r);if(c.warn)h('em','',c.warn,r)};
  const folder=(d,at,lv,open)=>{let name=d.name;while(lv&&d.dirs.size===1&&!d.files.length){d=[...d.dirs.values()][0];name+=' / '+d.name}
    const r=line(at,8+lv*20),tw=h('button','tw','',r),i=h('input','',null,r),a=h('button',lv?'n':'n top',name,r),z=h('small','z','',r),w=d.all.filter(c=>c.warn&&!c.blocked).length,blocked=d.all.filter(c=>c.blocked).length,kids=h('div','',null,at);let made=false;
    tw.type=a.type='button';i.type='checkbox';i.setAttribute('aria-label',name);i.disabled=blocked===d.all.length;if(blocked)h('em','',blocked+' 个需先处理',r);if(w)h('em','',`${w} 个要单独勾`,r);
    const show=v=>{open=v;kids.hidden=!v;tw.textContent=v?'▾':'▸';tw.setAttribute('aria-label',v?'收起':'展开');tw.setAttribute('aria-expanded',v);
      if(v&&!made){made=true;[...d.dirs.values()].sort((x,y)=>x.name.localeCompare(y.name,'zh')).forEach(x=>folder(x,kids,lv+1,items.length<=MANY));d.files.forEach(c=>file(c,kids,lv+1));sync()}};
    tw.onclick=a.onclick=()=>show(!open);
    const free=d.all.filter(c=>!c.blocked&&!c.warn),some=()=>d.all.filter(c=>c.on).length;
    i.onchange=()=>{if(!free.length){show(true)}else{const v=!free.every(c=>c.on);free.forEach(c=>c.on=v);if(!v)d.all.forEach(c=>c.on=false)}changed()}; // 有提醒的要单独勾
    syncs.push(()=>{const n=some();i.checked=n>0&&n===d.all.length;i.indeterminate=n>0&&n<d.all.length;z.textContent=(n&&n<d.all.length?`${n} / `:'')+`${d.all.length} 个　${fmt(d.all.reduce((x,c)=>x+c.size,0))}`});
    show(open)};
  const sync=()=>syncs.forEach(f=>f());folder(root,box,0,open);return sync}
async function askCommit(first=false){
  if(working||repo.error||dlg.open)return;if(!repo.head)return ask({title:'先开一条支线',text:'当前存档没有分支保护。请先从当前位置开支线，再存一版。'});
  const at=repo.path,refs=repo.refs,head=repo.head;let list;
  const moved=()=>{if(repo.path!==at)return true;if(repo.refs===refs&&repo.head===head)return false;
    toast('存档位置已变化，请重新打开清单');return true};
  working='正在核对文件，大项目可能需要几分钟';bar();
  try{list=await call('changes',{path:at})}
  catch(e){if(repo.path===at&&!dlg.open)return ask({title:'没读到改动',text:String(e)});return}
  finally{working=false;bar()}
  if(dlg.open||moved())return;
  if(!list.length){toast('没有要存的改动');return reload(repo.path)}
  const olds=list.filter(c=>c.kind!=='新增'),news=list.filter(c=>c.kind==='新增'),many=!first&&news.length>MANY;
  const blocked=list.filter(c=>c.blocked);
  list.forEach(c=>c.on=!c.blocked&&!c.warn&&(c.kind!=='新增'||!many));let ta,mine=first; // mine：说明是自己写的，就不再替着拟
  const r=await ask({title:`存一版到「${repo.head||'当前位置'}」`,ok:'存档',ready:()=>ta?.value.trim()&&list.some(c=>c.on),build:f=>{
    h('label','f','这版改了什么',f).htmlFor='msg';ta=h('textarea','',null,f);ta.id='msg';ta.rows=2;ta.placeholder='比如：第二章分镜重画';if(first)ta.value='第一版';ta.oninput=()=>mine=!!ta.value;ta.onfocus=()=>{if(!mine)ta.select()};
    const num=h('b','cnum','',f);if(many)h('p','k',`新文件有 ${news.length} 个，比较多，先没勾。要存的自己勾，整个文件夹可以一起勾。`,f);
    if(blocked.length){
      const details=h('details','more',null,f);details.open=blocked.length<=3;
      h('summary','alert',blocked.length===list.length?'这些文件暂时都不能存，请查看原因':`${blocked.length} 项暂时不能存，其他文件仍可勾选`,details);
      for(const c of blocked)h('div','',`${c.path}　${c.warn||'请检查文件后重试'}`,details)
    }
    const box=h('div','files',null,f),syncs=[],upd=()=>{syncs.forEach(s=>s());const on=list.filter(c=>c.on);if(!mine)ta.value=draft(on);num.textContent=`勾选了 ${on.length} / ${list.length} 个文件，共 ${fmt(on.reduce((a,c)=>a+c.size,0))}`;f.dispatchEvent(new Event('input'))};
    if(olds.length)syncs.push(tree(box,'改过的老文件',olds,true,upd));if(news.length)syncs.push(tree(box,'新文件',news,true,upd));upd();
    return()=>({files:list.filter(c=>c.on&&!c.blocked).map(({path,stamp})=>({path,stamp})),message:ta.value})}});
  if(r&&!moved())doing('commit',{...r,refs})}

/* ---------- 把文件夹加进来 ---------- */
async function askAdd(){if(working||dlg.open)return;let i;
  const path=await ask({title:'把一个文件夹加进来',ok:'下一步',ready:()=>i?.value.trim(),
    text:'以后这个文件夹就能存档、开支线、回到旧版。\n先数一遍里面有什么，下一步由你决定哪些存、哪些不存。文件不会被移动或改动。',
    build:f=>{h('label','f','文件夹位置',f).htmlFor='fp';const w=h('div','pickrow',null,f);i=h('input','',null,w);i.id='fp';i.type='text';i.placeholder='点右边选，或者把位置粘进来';
      const b=h('button','btn','选文件夹…',w);b.type='button';b.onclick=async()=>{b.disabled=true;try{const p=await call('pick_folder',{title:'选一个要开始存档的文件夹'});if(p){i.value=p;f.dispatchEvent(new Event('input'))}}finally{b.disabled=false}};return()=>i.value}});
  if(!path)return;toast('正在数里面的文件…',true);let p;try{p=await call('folder_preview',{path})}catch(e){return ask({title:'这个文件夹加不了',text:String(e)})}finally{$('toast').hidden=true}
  let on=[];
  if(!p.already){const cb=[];on=await ask({title:`「${p.name}」里存哪些`,ok:'开始用存档',ready:()=>cb.some(c=>c.checked),build:f=>{
      h('p','k','建议只存稿子和代码。视频、声音、3D 工程又大又多，存进来会很慢，还会多占一份地方，所以先没勾。',f);
      const box=h('div','files kinds',null,f);
      for(const k of p.kinds.filter(k=>k.files||p.big.some(b=>b[2]===k.key))){const l=h('label','',null,box),c=h('input','',null,l);c.type='checkbox';c.checked=k.on&&k.files>0;c.disabled=!k.files;c.value=k.key;c._k=k;cb.push(c);h('span','',k.name,l);h('small','',`${k.files} 个`,l);h('small','',fmt(k.size),l)}
      const sum=h('b','cnum','',f),more=h('div','more',null,f),upd=()=>{const s=cb.filter(c=>c.checked).map(c=>c._k),n=s.reduce((a,k)=>a+k.files,0),z=s.reduce((a,k)=>a+k.size,0);
        sum.textContent=`大约会存 ${n} 个文件，${fmt(z)}`+(z>524288e3?'。超过 500 MB，会比较慢':'');more.replaceChildren();
        const sect=(t,ls)=>{if(!ls.length)return;const d=h('details','',null,more);h('summary','',t,d);ls.slice(0,200).forEach(x=>h('div','',x,d));if(ls.length>200)h('div','',`还有 ${ls.length-200} 个`,d)},keys=new Set(s.map(k=>k.key));
        const bs=p.big.filter(b=>keys.has(b[2]));sect(`${bs.length} 个文件超过 20 MB，不存`,bs.map(b=>`${fmt(b[1])}　${b[0]}`));
        sect(`${p.nested.length} 个文件夹自己就有存档，不重复存`,p.nested);sect(`${p.links.length} 个指向别处的快捷文件夹，不存`,p.links);
        if(p.unread)h('div','',`有 ${p.unread} 个文件夹打不开，没数进去`,more);if(p.has_ignore)h('div','','原来就有一份“不存”的清单（.gitignore），会保留，新规则接在后面',more)};
      f.addEventListener('input',upd);upd();h('p','k','确认后会在文件夹里新建 .git（放存档）和 .gitignore（不存的清单），别的都不动。下一步再存第一版。',f);
      return()=>cb.filter(c=>c.checked).map(c=>c.value)}});
    if(!on)return}
  working='正在加进来';if(repo)bar();let at,err;try{at=await call('folder_start',{path:p.path,on});await scan(true)}catch(e){err=String(e)}finally{working=false;if(repo)bar()}
  if(err){await scan(true);return ask({title:'没有完全加好',text:err})}
  const r=repos.find(x=>x.path.toLowerCase()===at.toLowerCase());if(!r)return ask({title:'加好了，但没显示出来',text:'关掉版本画布再打开一次试试。'});
  open(r);document.querySelector('.repo[aria-current=true]')?.scrollIntoView({block:'nearest'});
  if(p.already)toast('这个文件夹本来就有存档，已经打开');else askCommit(true)}
async function askBranch(n){let i;
  const same=n===G.hd,r=await ask({title:'开一条支线',ok:'开支线',ready:()=>i?.value.trim(),
    text:`从「${n.point?'':where(n)+'：'}${n.s}」分出去，开好后就切到新支线上。`+(same&&repo.dirty?`\n没存的 ${repo.dirty} 处改动会原样跟着过去。`:''),
    build:f=>{h('label','f','支线名字',f).htmlFor='bn';i=h('input','',null,f);i.id='bn';i.type='text';i.placeholder='比如：试-手绘风';return()=>i.value}});
  if(r)doing('create_branch',{name:r,from:n.h})}
async function askSwitch(b){if(await sure({title:`切换到「${b}」`,ok:'切换',text:'项目文件夹里的文件会变成这条线的内容。切回来时，原来的内容还在。'}))doing('switch',{name:b})}
async function askRestore(n){if(await sure({title:'回到这一版',ok:'回到这一版',text:`${n.point?'':where(n)+'：'}${n.s}\n\n会在「${repo.head}」后面新加一个节点，内容和这一版一样。中间的存档一个都不会少，随时能再回来。`}))doing('restore',{rev:n.h})}


/* 当前工作树与存档动作共享一条工具栏，图内只放缩放和详情。 */
let gitPopup=null,gitAnchor=null;
function closeGitPopup(focus=false){
  const anchor=gitAnchor;
  if(gitPopup)gitPopup.hidden=true;
  if(anchor)anchor.setAttribute('aria-expanded','false');
  gitAnchor=gitPopup=null;
  clearTimeout(whoT);$('who').hidden=$('menu').hidden=true;
  if(focus&&anchor?.isConnected)anchor.focus({preventScroll:true});
}
function toggleGitPopup(trigger,popup,build){
  const opened=popup===gitPopup;closeGitPopup();
  if(opened||working)return;
  gitPopup=popup;gitAnchor=trigger;trigger.setAttribute('aria-expanded','true');
  popup.hidden=false;
  build(trigger,popup);
  const bounds=$('gitWorkspace').getBoundingClientRect(),r=trigger.getBoundingClientRect();
  popup.style.left=Math.max(8,Math.min(r.left-bounds.left,bounds.width-popup.offsetWidth-8))+'px';
  (popup.querySelector('input')||popup.querySelector('[aria-current=true]')||popup.querySelector('button'))?.focus({preventScroll:true});
}
function popupButton(parent,id,name,icon,box,build){
  const b=gitControl(parent,name,icon,()=>toggleGitPopup(b,box,build));
  b.id=id;b.setAttribute('aria-expanded','false');b.setAttribute('aria-controls',box.id);
  b.setAttribute('aria-haspopup','dialog');box.setAttribute('role','dialog');box.setAttribute('aria-label',name);
  return b
}
function showWorktrees(){
  listed='';list();
  $('gpTreeTitle').textContent='工作树 · '+repos.filter(r=>!r.demo).length;
  $('gpTreeFilter').value='';
  filterWorktrees()
}
function filterWorktrees(){
  const q=$('gpTreeFilter').value.trim().toLowerCase();
  const rows=$('repos').querySelectorAll('.rw');
  let results=0;
  for(const row of rows){
    row.hidden=!!q&&!row.dataset.index.includes(q);
    if(!row.hidden)results++
  }
  $('gpTreeEmpty').hidden=!!results||!q;
}
function showGitActions(_trigger,popup){
  popup.replaceChildren();
  const action=(name,key,run)=>{
    const b=gitControl(popup,name,key,()=>{closeGitPopup();run()});h('span','',name,b);return b
  };
  if(G?.hd)action('从当前版本开支线','add',()=>askBranch(G.hd)).classList.add('gp-small-branch');
  action('查找文件历史','file',askFind);
  action('查看任务与存档','task',()=>window.dispatchEvent(new CustomEvent('canvas-open-tasks',{detail:{path:repo.path}})));
  action('打开工作目录','folder',()=>reveal());
  const safe=action('本地备份点','safe',askSafe);safe.id='bSafe';
  h('small','',autos.has(repo.path)?'自动开启':'自动关闭',safe);
  if(canUndo())action(canUndo().name,'undo',askUndo);
}
function bar(){
  if(!repo)return;
  if(gitPopup?.id==='gpActions')closeGitPopup();
  const b=$('act');b.replaceChildren();b.hidden=false;
  const label=(message,cls='')=>h('span',cls,message,b);
  const caption=$('gpTreeName');
  caption.textContent=repo.name;caption.title=repo.path;
  $('gpTree').setAttribute('aria-label','工作树 · '+repo.name);
  if(repo.error){label('状态未知','busy').title=repo.error;btn('查看原因',()=>ask({title:'无法读取 Git 状态',text:repo.error}),b);btn('重试',()=>reload(repo.path).catch(e=>toast(String(e))),b);return}
  if(repo.busy){label('合并尚未结束，请先处理工作区。','busy');return}
  if(working){label((working===true?'正在处理':working)+'…','busy');return}
  if(G.hd){
    const branch=gitControl(b,'从当前版本开支线','add',()=>askBranch(G.hd),'gp-branch-action');
    h('span','','开支线',branch)
  }
  if(repo.dirty){
    const save=btn('存一版 · '+repo.dirty,()=>askCommit(),b,'go');
    save.title='查看 '+repo.dirty+' 项未存改动，选择要存档的文件';
  }else{
    const clean=label('已存档','gp-clean');clean.prepend(gitGlyph('stored'));clean.title='当前工作树没有待存改动'
  }
  const more=popupButton(b,'gpMore','更多 Git 操作','more',$('gpActions'),showGitActions);
  more.classList.add('gp-more');h('span','','工具',more);
  if(autos.has(repo.path))more.title='更多 Git 操作 · 自动备份点已开启';
}
function mountGitTools(){
  const space=$('gitWorkspace'),tools=$('gitTools'),canvas=$('stage').parentElement;
  tools.setAttribute('aria-label','Git 工具');
  const nav=h('div','gp-tools-nav');tools.prepend(nav);
  for(const id of ['lines','act'])$(id).classList.remove('box');
  const lines=$('lines');space.append(lines);lines.classList.add('gp-popup');
  popupButton(nav,'gpBranches','查找分支','branch',lines,showBranches);
  const trees=h('div','gp-popup',null,space);trees.hidden=true;trees.id='gpTrees';
  const heading=h('div','gp-head',null,trees);
  h('strong','','工作树',heading).id='gpTreeTitle';h('small','','只查看，不切换分支',heading);
  const input=h('input','gp-filter',null,trees);input.type='search';input.placeholder='搜索目录或当前分支';input.setAttribute('aria-label',input.placeholder);input.id='gpTreeFilter';
  input.oninput=filterWorktrees;
  const list=$('repos');trees.append(list);list.hidden=false;list.setAttribute('aria-label','项目工作树');
  const empty=h('p','gp-empty','没有匹配的工作树',trees);empty.hidden=true;empty.id='gpTreeEmpty';
  const work=popupButton(nav,'gpTree','工作树','folder',trees,showWorktrees);
  h('span','','工作树',work).id='gpTreeName';work.append(gitGlyph('down'));
  const more=h('div','gp-popup',null,space);more.id='gpActions';more.hidden=true;
  tools.append($('act'));
  const zoomBar=h('div','box gp-zoom',null,canvas),scale=h('button','ghost-btn','100%');
  scale.title='缩放至 100%';scale.id='gpScale';scale.onclick=()=>gitOverview?openOverviewPoint(gitOverview.highlight||sel||G.hd||G.nodes.at(-1)):zoom(1/view.k);
  for(const [id,key,text] of [['bAll','fit','适应窗口'],['bNew','latest','定位最新存档']]){
    const b=$(id);b.replaceChildren(gitGlyph(key));b.title=text;b.setAttribute('aria-label',text)
  }
  const current=gitControl(zoomBar,'定位当前版本','target',()=>locateInView(G?.hd));
  current.id='bCurrent';
  zoomBar.append($('bOut'),scale,$('bIn'),$('bAll'),current,$('bNew'));
}

/* ---------- 打开、列表、自动刷新 ---------- */
function open(r,keep){
  if(!r||r.demo){noGitTarget('工作树已离线，请重新选择。');return}
  if(!keep)hideOverview();
  $('gpBranches').disabled=false;$('gitWorkspace').classList.remove('gp-unavailable');
  closeGitPopup();const old=keep?new Set(G.all.map(n=>n.h)):null,was=keep&&sel?.h;
  const detail=keep&&repo?.path===r.path?gitDetailState():null;
  stopFly();repo=r;sel=null;if(!keep)hits=[];const see=spot;G=layout(r,folded());G.fresh=old&&new Set(G.all.filter(n=>!old.has(n.h)).map(n=>n.h));draw();mini();legend();bar();
  document.querySelectorAll('.repo').forEach(b=>b.setAttribute('aria-current',b._p===r.path));
  $('gpTreeName').title=r.path;
  const e=$('empty');e.hidden=!!G.nodes.length;if(!G.nodes.length)e.textContent=r.error?'无法读取项目，请先检查 Git 状态。':`这个项目一次档都没存过，有 ${r.dirty} 处改动没存。`;
  $('map').hidden=$('mapv').hidden=!G.nodes.length;
  $('bCurrent').hidden=!G.hd;
  $('bNew').hidden=G.hd===G.nodes.at(-1);
  const world=$('world');clearTimeout(open.t);world.classList.remove('intro');
  if(!keep&&gitMotion()&&G.nodes.length<=180){
    world.classList.add('intro');open.t=setTimeout(()=>world.classList.remove('intro'),430)
  }
  if(keep){refreshGitSearch(false,true);paint();const w=G.by.get(was);pick(w&&!w.ch.hide?w:null,detail);if(see)pickPoint(see.h,see.all);return}
  $('info').hidden=true;G.area=historyArea();spot=null;$('q').value=$('qn').textContent='';try{localStorage.last=r.path}catch{}
  gitHitNodes.clear();gitSearchOpened=false;$('qSteps').hidden=true;
  firstView()}
const title=r=>r.name.length<4?r.path.split('\\').slice(-2).join(' / '):r.name;
let listed='';
function list(){const nav=$('repos'),top=nav.scrollTop;
  const key=JSON.stringify([showHidden,[...pins],[...hides],repos.map(r=>[r.path,r.refs,r.dirty,r.error,r.busy]),oText]);if(key===listed)return;listed=key;nav.replaceChildren();
  const last=r=>r.commits.at(-1)?.d||'';
  repos.sort((a,b)=>(!!a.demo-!!b.demo)||(pins.has(b.path)-pins.has(a.path))||(Date.parse(last(b))||0)-(Date.parse(last(a))||0));
  const real=repos.filter(r=>!r.demo),hid=real.filter(r=>hides.has(r.path)),rows=[...real.filter(r=>!hides.has(r.path)),...(hid.length?[null]:[]),...(showHidden?hid:[])];
  for(const r of rows){if(!r){const e=h('button','hid',`${showHidden?'▾':'▸'} 藏起来的 ${hid.length} 个`,nav);e.onclick=()=>{showHidden=!showHidden;list()};continue}
    const w=h('div','rw',null,nav),b=h('button','repo',null,w),dots=h('button','dots','⋯',w);dots.setAttribute('aria-label',`${title(r)} 的更多操作`);dots.onclick=w.oncontextmenu=e=>menu(e,r);b._p=r.path;w.dataset.index=(r.name+' '+r.head+' '+r.path).toLowerCase();hint(w,r);{const s=starter(r);face(s||'',b);b.setAttribute('aria-description',s?`最早是用 ${aiName(s)} 开始的`:'不确定是哪个 AI 开始的')}b.setAttribute('aria-current',repo?.path===r.path);
    h('b',pins.has(r.path)?'pin':'',r.name,b).title=r.path;const s=h('span','',null,b),n=Object.keys(r.branches).length;
    s.append((r.head||'未在分支')+' · ',r.commits.length?`${r.commits.length} 次存档${n>1?`，${n} 条线`:''}`:'没存过档');if(r.error)h('em','',' · 状态未知',s);else if(r.dirty)h('em','',` · ${r.dirty} 处没存`,s);
    b.onclick=()=>gitPane.open(r.path)
  }
  if(gitPopup?.id==='gpTrees')filterWorktrees();
  nav.scrollTop=top}
let sig={};
async function reload(path){const r=await call('read',{path});repos=repos.map(x=>x.path===path?r:x);delete sig[path];list();if(repo?.path===path&&gitActive())open(r,true)}
let scanning=0;
let gitScope=null;
async function scan(must){if(scanning&&!must)return;while(scanning)await new Promise(r=>setTimeout(r,150));scanning=1;try{const cur=repo;const had=new Map(repos.filter(r=>!r.demo).map(r=>[r.path,r]));
    const scope=gitScope;
    const rows=await call('scan',{have:Object.fromEntries([...had].map(([p,r])=>[p,r.seen])),scope});
    if(scope!==gitScope)return;
    repos=[...rows.filter(r=>!scope||scope.includes(r.path)).map(r=>r.same&&had.has(r.path)?{...r,commits:had.get(r.path).commits,points:had.get(r.path).points}:r),DEMO];
    if(repo&&!repo.demo){
      const f=repos.findIndex(x=>x.path===repo.path),r=repos[f];
      if(r&&repo===cur&&r.seen===cur.seen&&r.dirty===cur.dirty&&r.dirty_tracked===cur.dirty_tracked&&r.busy===cur.busy&&r.error===cur.error)repos[f]=cur;
      else if(!document.querySelector('dialog[open]')&&!working){
        if(r)open(r,true);
        else{open(DEMO);toast('当前项目已不在扫描结果中，请检查目录或硬盘连接。')}
      }
    }
    list();loadOrigins()}finally{scanning=0}}
async function tick(){if(document.hidden||!gitActive()||gitPopup||working||dlg.open||dr||!repo||repo.demo||$('gitWorkspace').inert)return;const p=repo.path;
  try{const s=await call('signature',{path:p});if(!gitActive()||gitPopup||repo?.path!==p||working||dlg.open||dr)return;
    if(sig[p]&&sig[p]!==s){const n=G.all.length,l=G.nodes.at(-1),x=l?l.x*view.k+view.x:0,seen=x>0&&x<size()[0];
      await reload(p);const m=G.all.length-n;if(m>0){toast(`多了 ${m} 次存档`);if(seen&&!sel)newest()}}
    sig[p]=s}catch{}}

const st=$('stage');let dr=null;
st.addEventListener('pointerdown',e=>{
  if(!G||dr||![0,1].includes(e.button))return;
  if(e.button===1)e.preventDefault();
  stopFly();
  dr={id:e.pointerId,button:e.button,x:e.clientX,y:e.clientY,vx:view.x,vy:view.y,m:false,t:e.target.closest('.node,.seg')};
  st.setPointerCapture(e.pointerId)
});
st.addEventListener('pointermove',e=>{
  if(gitOverview){overviewHint(overviewPoint(e));return}
  if(!dr){const s=e.target.closest('.seg');tip(s?G.segs[s.dataset.i]:null,e);return}
  if(dr.id!==e.pointerId)return;
  const dx=e.clientX-dr.x,dy=e.clientY-dr.y;
  if(!dr.m&&Math.hypot(dx,dy)<5)return;
  dr.m=true;st.classList.add('drag');tip(null);
  view.frame=null;view.x=dr.vx+dx;view.y=dr.vy+dy;apply()
});
st.addEventListener('pointerleave',()=>{if(gitOverview)overviewHint(null);tip(null)});
function endGitPointer(e){
  const d=dr;
  if(!d||d.id!==e.pointerId)return;
  dr=null;st.classList.remove('drag');
  if(e.type!=='pointerup'||d.m||d.button!==0)return;
  if(gitOverview){openOverviewPoint(overviewPoint(e));return}
  press(d.t)
}
for(const event of ['pointerup','pointercancel','lostpointercapture'])st.addEventListener(event,endGitPointer);
st.addEventListener('click',e=>{const t=e.target.closest('.node,.seg');if(t&&!e.detail)press(t)}); // 读屏等辅助工具
function press(t){if(t?.dataset.p)pickPoint(t.dataset.p);else if(t?.classList.contains('seg'))openSeg(G.segs[t.dataset.i]);else if(t?.classList.contains('ghost'))askCommit();else{const n=t?G.by.get(t.dataset.h):null;pick(n);if(n)clear(n)}}
/* 详情栏别挡住点中的节点，也别挡住后面的“存一版”圆圈 */
function clear(n){
  const width=graphWidth(),height=size()[1],X=n.x*view.k+view.x,Y=n.y*ky()+view.y;
  const left=Math.min(86*view.k,width*.33),extra=n===G.hd&&G.ghost&&width>(S+145)*view.k?(S+57)*view.k:left;
  const ax=Math.max(left,Math.min(width-extra,X));
  const ay=Math.max(Math.min(137*view.k,height*.4),Math.min(height-Math.min(90*view.k+64,height*.45),Y));
  if(ax!==X||ay!==Y)fly({k:view.k,x:view.x+ax-X,y:view.y+ay-Y},220)
}
st.addEventListener('wheel',e=>{
  if(!G)return;
  e.preventDefault();if(dr)return;
  if(gitOverview){
    if(e.deltaY<0)openOverviewPoint(overviewPoint(e));
    return
  }
  const unit=e.deltaMode===1?16:e.deltaMode===2?size()[1]:1;
  if(e.shiftKey||!e.ctrlKey&&Math.abs(e.deltaX)>Math.abs(e.deltaY)){
    stopFly();view.frame=null;view.x-=(e.deltaX||e.deltaY)*unit;apply()
  }else{
    const r=st.getBoundingClientRect();
    zoom(Math.exp(-Math.max(-180,Math.min(180,e.deltaY*unit))*.0017),e.clientX-r.left,e.clientY-r.top)
  }
},{passive:false});
addEventListener('keydown',e=>{if(!gitActive()||$('gitWorkspace').inert||!G||gitPopup||document.querySelector('dialog[open]')||e.target.matches?.('input,textarea,select')||e.isComposing||e.keyCode===229||e.defaultPrevented||e.target.isContentEditable||e.ctrlKey||e.metaKey||e.altKey)return;
  const arrow=!e.shiftKey&&/^Arrow(Left|Right|Up|Down)$/.test(e.key);
  const move=here=>(G.cursor??=createGraphCursor())(G.nodes,here,e.key);
  if(gitOverview){
    if(e.key==='Escape'){hideOverview();apply();e.preventDefault();return}
    if(e.target.closest?.('button,summary,#info'))return;
    const here=gitOverview.highlight||sel||G.hd||G.nodes.at(-1);
    if(e.key==='Enter'||e.key===' '||e.key==='+'){e.preventDefault();openOverviewPoint(here)}
    else if(arrow){
      e.preventDefault();overviewHint(move(here)||here)
    }else if(e.key==='Home'||e.key==='End'){
      e.preventDefault();overviewHint(e.key==='Home'?G.nodes[0]:G.nodes.at(-1))
    }
    return
  }
  const n=document.activeElement.closest?.('.node,.seg');
  if(n&&(e.key==='Enter'||e.key===' ')){e.preventDefault();press(n)}
  if(e.key==='Escape')pick(null);
  if(arrow&&(n||e.target===document.body||e.target===st)){
    const here=sel||G.by.get(n?.dataset.h);
    const t=here?move(here):G.hd||G.nodes.at(-1);
    e.preventDefault();
    if(t){pick(t);go(t,Math.max(FAR,view.k))}
  }
});
$('map').title='点击或拖动，查看对应的提交和分支';
$('map').onpointerdown=e=>{
  if(e.button!==0)return;
  e.currentTarget.setPointerCapture(e.pointerId);moveMap(e,true)
};
$('map').onpointermove=e=>{if(e.currentTarget.hasPointerCapture(e.pointerId))moveMap(e,false)};
$('bNew').onclick=()=>locateInView(G?.nodes.at(-1));$('bAll').onclick=()=>G&&all();$('bIn').onclick=()=>G&&zoom(1.3);$('bOut').onclick=()=>G&&zoom(1/1.3);
// 输入只定位，不改变工作树。第一次回车打开眼前的结果，后续回车再前进。
function gitTextHit(n,value){
  return /^[0-9a-f]{4,40}$/.test(value)&&n.h.startsWith(value)||
    [n.s,n.b,...(G.flags.get(n.h)||[])].some(text=>text?.toLowerCase().includes(value))||
    (n.f||[]).some(([,file])=>file.toLowerCase().includes(value))
}
function seek(move=true){
  const match=hits[hi];
  $('qn').textContent=match?(hits.length-hi)+'/'+hits.length:$('q').value.trim()?'没找到':'';
  $('qSteps').hidden=hits.length<2;
  for(const n of G.shown||[]){
    n.t?.classList.toggle('hit',gitHitNodes.has(n));
    n.g?.classList.toggle('gp-match',n===match)
  }
  if(move&&match)go(match,Math.max(view.k,1))
}
function refreshGitSearch(move=true,keep=false){
  if(!G)return;
  const v=$('q').value.trim().toLowerCase();
  const previous=keep&&hits[hi]?.h;
  if(!keep&&v&&folded()&&G.all.some(n=>n.ch.hide&&gitTextHit(n,v))){
    saved('fold:'+repo.path,false);open(repo,true)
  }
  hits=v?G.nodes.filter(n=>gitTextHit(n,v)):[];
  const index=previous?hits.findIndex(n=>n.h===previous):-1;
  hi=index<0?hits.length-1:index;
  if(index<0)gitSearchOpened=false;
  gitHitNodes.clear();for(const node of hits)gitHitNodes.add(node);
  seek(move)
}
function openGitMatch(direction){
  if(!hits.length||!G)return;
  if(direction)hi=(hi-direction+hits.length)%hits.length;
  gitSearchOpened=true;pick(hits[hi]);seek()
}
$('find').onclick=e=>{if(!e.target.closest('button'))$('q').focus()};
$('qPrev').onclick=()=>{openGitMatch(-1);$('q').focus()};
$('qNext').onclick=()=>{openGitMatch(1);$('q').focus()};
$('q').oninput=e=>{if(!e?.isComposing)refreshGitSearch()};
$('q').addEventListener('compositionend',()=>refreshGitSearch());
$('q').onkeydown=e=>{
  if(e.isComposing||e.keyCode===229)return;
  if(e.key==='Enter'){
    e.preventDefault();openGitMatch(e.shiftKey?-1:gitSearchOpened&&sel===hits[hi]?1:0)
  }else if(e.key==='Escape'){
    e.preventDefault();$('q').value='';refreshGitSearch();$('q').blur()
  }
};

/* ---------- 顶上一条就是标题栏 ---------- */
const win=window.__TAURI__.window.getCurrentWindow(),WIN={wMin:()=>win.minimize(),wMax:()=>win.toggleMaximize(),wX:()=>win.close()};
const shape=async()=>{const m=await win.isMaximized();document.body.classList.toggle('max',m);$('wMax').setAttribute('aria-label',m?'还原':'最大化')};
for(const k in WIN)$(k).onclick=WIN[k];
/* 开着弹窗时外面都点不动，但窗口照样要能拖、能关：点在这一条上时按位置认按钮 */
function onBar(e){
  if(e.target.tagName!=='DIALOG'||e.target.id==='preferences')return null;
  const tools=$('lcWin');
  if(e.clientY>=tools.getBoundingClientRect().bottom)return null;
  return [...tools.children].find(b=>{const r=b.getBoundingClientRect();return e.clientX>=r.left&&e.clientX<r.right})||'drag'
}
addEventListener('mousedown',e=>{if(!e.button&&onBar(e)==='drag'){e.preventDefault();e.detail===2?win.toggleMaximize():win.startDragging()}},true);
addEventListener('click',e=>{const b=onBar(e);if(b){e.stopPropagation();if(b!=='drag')b.onclick?.()}},true);
addEventListener('pointermove',e=>{const b=onBar(e);for(const x of $('lcWin').children)x.classList.toggle('hov',x===b)},{passive:true});

/* 仅在 Git 面板可见时使用键盘、检查签名、绘制缩略图。 */
function gitActive(){return !$('gitWorkspace').hidden}
function noGitTarget(message){
  hideOverview();
  closeGitPopup();stopFly();repo=G=sel=spot=null;hits=[];gitHitNodes.clear();gitSearchOpened=false;$('qSteps').hidden=true;
  $('world').replaceChildren();$('q').value=$('qn').textContent='';
  $('info').hidden=$('map').hidden=$('mapv').hidden=$('tip').hidden=true;
  const e=$('empty');e.hidden=false;e.textContent=message;
  const b=$('act');b.hidden=false;b.replaceChildren();
  btn('重新检查',()=>gitPane.open(),b);
  const branch=$('gpBranches');branch.disabled=true;branch.textContent='无可用分支';
  $('gpTreeName').textContent='选择工作树';
  $('gpTree').setAttribute('aria-label','选择工作树');
  $('gitWorkspace').classList.add('gp-unavailable')
}
const gitPane=(()=>{
  let generation=0;
  const recent=new Map();
  function keepPlace(){
    if(!repo?.path||!G||repo.demo||$('gitWorkspace').inert)return;
    recent.delete(repo.path);
    recent.set(repo.path,{query:$('q').value,hit:hits[hi]?.h,opened:gitSearchOpened,selected:sel?.h,backup:spot?.h,all:spot?.all,
      pose:{...(destination||view)},area:G.area,overview:!!gitOverview,detail:gitDetailState(),seen:repo.seen,offset:$('info').scrollTop});
    if(recent.size>32)recent.delete(recent.keys().next().value)
  }
  function restorePlace(target){
    const saved=recent.get(target.path);
    if(!saved||target.error)return false;
    $('q').value=saved.query;
    if(saved.query){
      $('q').oninput();
      const index=hits.findIndex(n=>n.h===saved.hit);
      if(index>=0){hi=index;gitSearchOpened=!!saved.opened;seek()}
    }
    stopFly();
    const item=G.by.get(saved.selected);
    if(saved.backup)pickPoint(saved.backup,saved.all);
    else if(item&&!item.ch.hide)pick(item,saved.detail);
    $('info').scrollTop=saved.offset;
    if(target.seen===saved.seen){view={...saved.pose};adaptHistory(saved.area);apply()}
    else if(item&&!item.ch.hide)go(item,saved.pose.k);
    if(saved.overview)showOverview();
    return true
  }
  const isLive=g=>generation===g&&gitActive();
  // 打开设置或离开 Git 时落到目标位置，避免返回时选中的提交仍在屏幕外。
  function finishFlight(){
    if(!destination)return;
    view=destination;stopFly();apply()
  }
  function close(){
    keepPlace();finishFlight();
    generation++;closeGitPopup();
    $('gitWorkspace').removeAttribute('aria-busy');$('gitWorkspace').inert=false;
    cancelAnimationFrame(raf);raf=0;dr=null;st.classList.remove('drag');tip(null);
    $('toast').hidden=true;
  }
  async function display(path=null,rev=null,scope=gitScope){
    if(working||!gitActive()||document.querySelector('dialog[open]:not(#preferences)'))return false;
    if(repo?.path&&path&&path!==repo.path)keepPlace();
    if(globalThis.canvasPortable){
      if(!scope?.length||!path||!scope.includes(path))return false;
      gitScope=scope;
      if(repo&&!scope.includes(repo.path)){repo=null;G=null;sel=null;spot=null;listed=''}
    }
    closeGitPopup();
    const current=++generation,space=$('gitWorkspace');
    let last=repo?.path;
    if(!last)try{last=localStorage.last}catch{}
    space.setAttribute('aria-busy','true');space.inert=true;
    try{
      await scan(true);
      if(!isLive(current))return false;
      const target=gitChoice(repos,path,last);
      if(!target){noGitTarget(path?'指定的工作树已离线，请重新选择。':'未找到星屿便签的工作树。');return false}
      const resume=repo?.path===target.path&&!!G;
      measure();open(target,resume);
      if(rev)locateGit(rev);
      else if(!resume&&!restorePlace(target)&&G.hd&&G.rows>5)go(G.hd,1);
      window.dispatchEvent(new Event('canvas-git-opened'));
      loadAutos().catch(()=>{});
      return true
    }catch(e){if(isLive(current))noGitTarget(String(e));return false}
    finally{if(current===generation){space.removeAttribute('aria-busy');space.inert=false}}
  }
  function resized(){
    if(!gitActive())return;
    measure();if(!G)return;
    closeGitPopup();mini();apply()
  }
  mountGitTools();
  const observer=new ResizeObserver(resized);observer.observe(st);
  addEventListener('pointerdown',e=>{
    if(!gitPopup||gitPopup.contains(e.target)||gitAnchor?.contains(e.target)||$('menu').contains(e.target))return;
    closeGitPopup()
  },true);
  addEventListener('keydown',e=>{
    if(!gitActive()||document.querySelector('dialog[open]'))return;
    if(gitPopup&&e.key==='Escape'&&!e.isComposing&&e.keyCode!==229){
      if(!$('menu').hidden){$('menu').hidden=true;return}
      closeGitPopup(true);e.preventDefault();e.stopImmediatePropagation()
    }
  },true);
  return {open:display,close,finishFlight,snapshot(){keepPlace();return recent.get(repo?.path)},
    recall(path,s){if(path&&s?.pose)recent.set(path,s)},
    focusSearch(early){
      if(!gitActive()||!G)return;
      const filter=gitPopup?.querySelector('.gp-filter');
      if(filter){filter.focus();filter.select();return}
      closeGitPopup();const field=$('q');field.focus({preventScroll:true});
      if(early?.edited){
        field.value=early.value;refreshGitSearch();
        if(early.open)openGitMatch(0);
        field.setSelectionRange(early.start,early.end)
      }else field.select()
    },
    currentPath:()=>repo?.path||null,busy:()=>!!working}
})();
let dpr=devicePixelRatio;
addEventListener('resize',()=>{shape();if(!gitActive())return;measure();if(!G)return;if(dpr!==devicePixelRatio){dpr=devicePixelRatio;mini()}apply()});
shape();
addEventListener('contextmenu',e=>{if(!/INPUT|TEXTAREA/.test(e.target.tagName))e.preventDefault()});

// 本机接口的独立试用仓白名单随首轮扫描建立，未打开 Git 页时无需画图。
scan().then(async()=>{
  await arrive();setInterval(renew,5000);
  (async function loop(){const t=performance.now();await tick();setTimeout(loop,Math.max(4000,(performance.now()-t)*10))})();
  setInterval(()=>{if(!document.hidden&&gitActive()&&!working&&!dlg.open&&!gitPopup)scan().catch(e=>toast(String(e)))},60000)
}).catch(e=>{if(gitActive())noGitTarget('没读到项目：'+e)});
