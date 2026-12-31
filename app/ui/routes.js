'use strict';
/* 发展路线用于解释试验和成果，真实 Git 父节点始终由源码仓的视图提供。 */
function routeGraph(project,width,height,compact=false){
  const items=[],byId=new Map(),lanes=new Map(),focus=new Set();
  for(const n of project.versions||[]){
    if(!n?.id||byId.has(n.id))continue;
    const lane=Math.trunc(Number(n.lane)||0);
    const i={n,lane,id:n.id,y:0,w:0,x:0};
    byId.set(n.id,i);items.push(i);
    if(!lanes.has(lane))lanes.set(lane,[]);
    lanes.get(lane).push(i);
  }
  const current=byId.get(project.current)||items.at(-1);
  for(let i=current;i&&!focus.has(i.id);i=byId.get(i.n.parent))focus.add(i.id);
  const all=[...lanes.keys()].sort((a,b)=>a-b);
  const major=lanes.has(0)?0:all[0],main=lanes.get(major)||[];
  const multiple=all.length>1;
  const workspace=!!project.commitRoute||project.demo===false;
  const cols=main.length;
  // 两份稿件在最窄的 320px 区域仍然放得下。优先收紧留白，不把文字缩成一片。
  const pair=workspace&&compact&&!multiple&&cols===2&&width<440;
  const margin=pair?12:compact?24:46,gap=pair?20:compact?23:28;
  const fitW=pair?width:Math.max(width,compact?680:860);
  const stepW=pair?Math.max(106,Math.min(126,Math.round(width*.32))):compact?126:148;
  const laneH=workspace?Math.round(Math.min(210,Math.max(144,(height-205)/2))):
    compact?202:Math.min(266,Math.max(223,(height-38)/3.03));
  const endW=pair?Math.max(170,Math.min(208,width-stepW-gap-2*margin)):
    workspace?(compact?208:238):compact?174:Math.max(244,Math.min(302,fitW*.238));
  const altW=workspace?(compact?184:206):compact?146:Math.max(174,Math.min(224,fitW*.18));
  const footW=compact?120:Math.max(148,Math.min(186,fitW*.153));
  for(const [lane,entries] of lanes){
    const row=all.indexOf(lane)-all.indexOf(major);
    for(const i of entries){
      i.y=laneH*row;i.main=lane===major;i.workspace=workspace;
      i.tone=i.main?0:1+(2*(Math.abs(row)-1)+(row>0?1:0))%6;
      i.on=focus.has(i.id);i.current=i===current;i.tail=i===entries.at(-1);
      i.image=i.n.cover||i.n.media?.[0]?.poster||'';
      i.video=i.n.media?.some(m=>m.type==='video');
      i.card=!!(i.current||(!i.main&&(i.tail||i.n.milestone))||i.n.card);
      i.foot=!!(!i.card&&i.n.milestone&&i.image);
      i.w=i.card?(i.current?endW:altW):i.foot?footW:workspace?stepW:i.n.commit&&i.n.milestone?(compact?112:150):compact?65:85;
      i.h=i.card&&i.n.commit?(i.current?166:124):i.card?Math.round(i.w*.565)+(compact?61:79):i.foot?Math.round(i.w*.565)+100:workspace?146:78;
      i.leftEdge=()=>i.x-(i.card?i.w/2:0);i.rightEdge=()=>i.x+(i.card?i.w/2:0);
    }
  }
  // 中央主轴分配间距，分叉点到主成果留一个较宽区间，给旁支预览让位。
  const reserved=main.reduce((a,i)=>a+i.w,0);
  const gaps=Math.max(1,cols-1);
  const extra=Math.min(workspace?24:Infinity,Math.max(0,(fitW-2*margin-reserved-gaps*gap)/gaps));
  let x=margin;
  for(const i of main){
    i.x=x+i.w/2;
    x=i.x+i.w/2+gap+extra;
  }
  const branchLanes=all.filter(l=>l!==major).sort((a,b)=>Math.abs(a-major)-Math.abs(b-major));
  for(const lane of branchLanes){
    const group=lanes.get(lane);
    const parent=byId.get(group[0].n.parent);
    const from=parent?.x??Math.max(0,margin-65);
    const edge=main.at(-1)?.x??fitW;
    let next=from+Math.max(compact?72:116,(parent?.w||0)*.52);
    for(const i of group){
      const start=byId.get(i.n.parent);
      const minimum=start?start.rightEdge()+(compact?50:70):0;
      if(workspace&&start&&start.lane!==i.lane)next=Math.max(next,start.x+start.w/2+64);
      i.x=Math.max(next+i.w/2,minimum+i.w/2,!workspace&&group.length===1?from+(edge-from)*.55:0);
      next=i.x+i.w/2+(compact?45:72);
    }
  }
  // 稳定里程碑之前的历史留在中性色；只突出其后的选定方案。
  const hot=new Set();
  for(let i=current;i&&!hot.has(i.id);i=byId.get(i.n.parent)){
    hot.add(i.id);if(i.n.milestone&&!i.current)break
  }
  const links=[];
  let x0=Infinity,x1=-Infinity,y0=Infinity,y1=-Infinity;
  for(const i of items){
    const p=byId.get(i.n.parent);
    if(p&&p!==i)links.push({from:p,to:i,active:p.on&&i.on,hot:hot.has(p.id)&&hot.has(i.id)});
    i.hot=hot.has(i.id);
    x0=Math.min(x0,i.x-i.w/2);x1=Math.max(x1,i.x+i.w/2);
    y0=Math.min(y0,i.y-(i.foot?64:i.h/2));
    y1=Math.max(y1,i.y+(i.foot?i.h:i.h/2));
  }
  if(!items.length)x0=x1=y0=y1=0;
  if(multiple&&!compact){y0-=6;y1+=6}
  return {items,links,byId,current,focus,lanes,workspace,compact,inset:pair?margin:28,bounds:{x0,y0,x1,y1,w:x1-x0,h:y1-y0}};
}

// 普通打开优先读清最近的内容，只有主动要求全图时才缩成概览。
function routeFrame(layout,width,height,focus,overview=false){
  const b=layout.bounds;
  const top=16,bottom=78,space=Math.max(1,height-top-bottom);
  const inset=layout.inset??28;
  const fit=Math.min((width-2*inset)/Math.max(b.w,1),space/Math.max(b.h,1),1);
  const k=overview?Math.max(.001,fit):fit>=.94?fit:1;
  const ky=Math.max(k,.36);
  const target=layout.byId.get(focus)||layout.current;
  let x=(width-b.w*k)/2-b.x0*k,y=top+(space-b.h*ky)/2-b.y0*ky;
  if(target&&!overview){
    if(b.w*k>width-2*inset){
      const edge=width-32-target.w*k/2;
      x=(focus?width/2:edge)-target.x*k;
      x=Math.min(inset-b.x0*k,Math.max(x,width-inset-b.x1*k));
    }
    if(b.h*ky>space){
      y=top+space/2-target.y*ky;
      y=Math.min(top-b.y0*ky,Math.max(y,height-bottom-b.y1*ky));
    }
  }
  return {x:Math.round(x),y:Math.round(y),k}
}

// 在概览中保留每条线的顺序和真实数量。按图上位置分组，平移时组内节点保持不变。
function routeGroups(layout,k,selected){
  const groups=[];
  for(const lane of layout.lanes.values()){
    let group;
    for(const item of lane){
      if(!group||(item.x-group.list[0].x)*k>=124){
        group={list:[],point:item};groups.push(group)
      }
      group.list.push(item);
      if(item.id===selected||group.point.id!==selected&&
        (item.current||item.n.milestone&&!group.point.current))group.point=item
    }
    const last=groups.at(-1);
    if(last&&last.list.length===1&&groups.length>1){
      const prev=groups.at(-2);
      if(prev.point.lane===last.point.lane&&(last.point.x-prev.list.at(-1).x)*k<52){
        prev.list.push(last.point);
        if(last.point.id===selected||prev.point.id!==selected&&last.point.current)prev.point=last.point;
        groups.pop()
      }
    }
  }
  for(const g of groups){
    g.x=(g.list[0].x+g.list.at(-1).x)/2;
    g.current=g.list.some(i=>i.current);
    g.selected=g.list.some(i=>i.id===selected);
    g.branch=g.list.findLast(i=>!i.main&&i.n.branch)?.n.branch;
  }
  return groups
}

// 先从父链或明确选择中确定目标，再决定是否需要读文件。预读缓存不能改变对照对象。
function routePairPlan(project,node,other=null,medIndex=0){
  const here=node.media||[],source=here[medIndex]||here[0];
  const type=source?.type||node.previewType;
  if(!type)return null;
  const supports=n=>n.media?.some(m=>m.type===type)||n.previewType===type;
  if(other)return other!==node&&supports(other)?{target:other,type}:null;
  if(here.length>1&&here.filter(m=>m.type===type).length>1)return {target:node,type};
  const byId=new Map((project.versions||[]).map(v=>[v.id,v]));
  const seen=new Set([node.id]);
  for(let p=byId.get(node.parent);p&&!seen.has(p.id);p=byId.get(p.parent)){
    seen.add(p.id);
    if(supports(p))return {target:p,type,previous:true}
  }
  return null
}

function routePairs(project,node,other=null,medIndex=0,plan=routePairPlan(project,node,other,medIndex)){
  if(!plan)return null;
  const {target,type,previous}=plan,all=[];
  let a=-1,b=-1;
  const here=node.media||[],source=here[medIndex]||here[0];
  for(const n of project.versions||[])for(const m of n.media||[]){
    if(!m?.url&&m?.text==null)continue;
    if(m.type===type){
      if(n===node&&(target===node?a<0:m===source))a=all.length;
      else if(n===target&&b<0)b=all.length
    }
    all.push({...m,nodeId:n.id})
  }
  if(a<0||b<0)return null;
  return previous?{all,a:b,b:a}:{all,a,b}
}

// 对焦时记录节点在视口中的相对位置。改变窗口或开合详情会改变行距与列距。
function routeAnchor(layout,camera,width,height,id){
  const {x,y,k}=camera,ky=Math.max(k,.36);
  const item=id?layout.byId.get(id):null;
  let anchor=item,minimum=Infinity;
  if(!item)for(const candidate of layout.items){
    const d=(candidate.x*k+x-width/2)**2+(candidate.y*ky+y-height/2)**2;
    if(d<minimum){anchor=candidate;minimum=d}
  }
  if(!anchor)return {...camera};
  return {...camera,id:anchor.id,rx:(anchor.x*k+x)/width,ry:(anchor.y*ky+y)/height}
}
function restoreRouteAnchor(layout,camera,width,height){
  const {x,y,k,id,rx,ry}=camera,anchor=layout.byId.get(id);
  if(!anchor||![rx,ry].every(Number.isFinite))return {x,y,k};
  return {x:rx*width-anchor.x*k,y:ry*height-anchor.y*Math.max(k,.36),k}
}

// 两个工作树可能同名，逐级补足能区分它们的末尾目录。
function routeTreeNames(paths){
  const parts=[...new Set(paths.filter(Boolean))].map(p=>[p,p.split(/[\\/]/).filter(Boolean)]);
  const names=new Map();
  for(const [path,s] of parts){
    let n=1;
    while(n<s.length&&parts.some(([other,t])=>path!==other&&t.slice(-n).join('/')===s.slice(-n).join('/')))n++;
    names.set(path,s.slice(-n).join(' / '))
  }
  return names
}

function createRoutes(ctx){
  const host=ctx.host,NS='http://www.w3.org/2000/svg';
  const glyph={
    chevron:'M5 9l7 7 7-7',back:'M19 12H5m7-7-7 7 7 7',right:'m9 5 7 7-7 7',
    close:'m5 5 14 14M19 5 5 19',more:'M5 12h.1m6.9 0h.1m6.9 0h.1',
    pin:'m8 3 12 12m-2-2-4 5-5-2-5-5 2-3 5-2m-1 9-7 7',
    flag:'M4.5 21V4c5-4 10 4 15 0v10c-5 4-10-4-15 0',
    book:'M4 3h7l4 4h5v14H4zM7 3v9l2-2 2 2V4',
    play:'M7 4.5 19 12 7 19.5Z',pause:'M8 6v12m8-12v12',
    sound:'M3 9h4l6-5v16l-6-5H3ZM16 9q3 3 0 6m3-9q6 6 0 12',
    muted:'M3 9h4l6-5v16l-6-5H3ZM17 9l5 6m0-6-5 6',
    history:'M4 5v5h5M4 10a8.5 8.5 0 1 1 .5 6M12 7v5l4 2',
    expand:'M14 4h6v6m0-6-6 6M10 20H4v-6m0 6 6-6',
    fit:'M3 9V3h6m6 0h6v6m0 6v6h-6m-6 0H3v-6',
    minimize:'M16 3v5h5m0-5-5 5M8 21v-5H3m0 5 5-5',
    compare:'M10 3v18m5-18v18M3 3h18v18H3z',swap:'M3 7h17l-5-5m6 15H4l5 5',
    open:'M3 8V4h7l3 3h8v13H3zm0 3h18',
    doc:'M5 2h9l5 5v15H5ZM14 2v6h5',film:'M3 5h18v14H3Zm7 4 5 3-5 3Z',
    copy:'M9 9h12v12H9ZM4 15H3V3h12v1',
    branch:'M5 8v8m0-2c0-5 13 1 13-6M8 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0M8 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0M21 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    shield:'M12 2 3.5 5v7q0 7 8.5 10 8.5-3 8.5-10V5ZM8.5 12l2.5 2.5 5-6',
    alert:'M12 2 3.5 5v7q0 7 8.5 10 8.5-3 8.5-10V5ZM12 7v5m0 4v.2',
    bot:'M12 2v4M9 2h3M2 12h2m16 0h2M7 6h10q3 0 3 3v7q0 3-3 3H7q-3 0-3-3V9q0-3 3-3M9 11v3m6-3v3',
    plus:'M12 4v16M4 12h16',minus:'M4 12h16',search:'M17 17l4 4M18 10.5a7.5 7.5 0 1 1-15 0 7.5 7.5 0 0 1 15 0',
    check:'m4 13 5 5L20 6',photo:'M3 4h18v16H3ZM3 17l6-7 6 7 2-3 4 4M16 8h.4',
    target:'M12 3v4m0 10v4M3 12h4m10 0h4M20 12a8 8 0 1 1-16 0 8 8 0 0 1 16 0M12 12v.2'
  };
  const el=(parent,tag='div',cls='',label)=>{
    const n=document.createElement(tag);if(cls)n.className=cls;if(label!=null)n.textContent=label;parent?.append(n);return n
  };
  const svg=(parent,tag,attrs={})=>{
    const n=document.createElementNS(NS,tag);for(const [k,v] of Object.entries(attrs))n.setAttribute(k,String(v));parent.append(n);return n
  };
  function icon(parent,name){
    const s=svg(parent,'svg',{class:'rt-icon rt-i-'+name,viewBox:'0 0 24 24','aria-hidden':true});
    svg(s,'path',{d:glyph[name]||glyph.doc});return s
  }
  function btn(parent,label,fn,key,cls=''){
    const n=el(parent,'button','rt-btn '+cls);n.type='button';
    if(key)icon(n,key);
    if(label)el(n,'span','',label);
    n.onclick=fn;return n
  }
  function ib(parent,title,name,fn){
    const b=btn(parent,null,fn,name,'rt-ib');b.title=title;b.setAttribute('aria-label',title);return b
  }
  function execute(fn,...args){
    try{return Promise.resolve(fn?.(...args)).catch(err=>say(String(err)))}
    catch(err){say(String(err));return Promise.resolve()}
  }
  function say(message){ctx.notify?.(message)}
  const currentYear=new Date().getFullYear();
  const dates=[undefined,'numeric'].map(year=>new Intl.DateTimeFormat('zh-CN',{
    year,month:'long',day:'numeric',hour:'2-digit',minute:'2-digit',hourCycle:'h23'
  }));
  const formatTime=t=>{
    const d=new Date(t*1000);
    if(!Number.isFinite(d.getTime())||t<=0)return '时间待核对';
    return dates[d.getFullYear()===currentYear?0:1].format(d)
  };
  const clamp=(n,low,high)=>Math.max(low,Math.min(n,high));
  const label=n=>n?.label||n?.title||'未命名';
  const title=n=>n?.title||n?.label||'未命名';
  const mediaOf=n=>n?.media||[];
  const available=uri=>typeof uri==='string'&&/^(blob:|data:(?:video|image|audio)\/|(?:\.?\/)?[a-z0-9_-]+\/|asset:\/\/|https?:\/\/(?:asset|tauri|canvas-stream)\.localhost\/)/i.test(uri);
  const poster=n=>n.cover||mediaOf(n)[0]?.poster||'';
  const pauseFlag=s=>/暂停|搁置/.test(s||'');
  let project,root,sheet,stage,layer,lines,nodes,zoomOut,zoomIn,zoomText,map,modes,drawer,menu,findInput,findBar,findCount;
  let search='',hit=-1,view='route',node=null,medIndex=0,section=0,detailZoomed=false,layout,resize;
  let results=[],openedMatch=false,prevHit,nextHit;
  const matching=new Set();
  let renderId=0,phase=0,x=0,y=0,k=1,autoFit=true,drag=null,player=null,watchKey,abort,menuOwner;
  let restorePosition=null,preview=null,beforeDrawer=null,pairing=null,cursor=null;
  let stageWidth=0,stageHeight=0;
  // 搜索词、详情和滚动只在当前会话流转，不能从一个项目带到另一个项目。
  const sessions=new Map();
  let routePosition=null,galleryTop=0,galleryOrigin=null;
  let galleryPage=null,gridQuery=null,gridRows=[],lastProduct=null,lastMatch=null;
  const products=new Map();
  function camera(id){
    return routeAnchor(layout,{x,y,k},stageWidth||stage.clientWidth,stageHeight||stage.clientHeight,id)
  }
  function capturePosition(){
    if(view==='route'&&layout&&stage)routePosition=autoFit===true?null:autoFit==='all'?{all:true}:camera();
    if(view==='gallery')galleryTop=sheet?.querySelector('.rt-gallery')?.scrollTop||0
  }
  function snapshot(){
    if(!project||!root||!findBar)return null;
    capturePosition();
    const item=node?.media?.[medIndex];
    return {project:project.routeKey||project.id,node:node?.id,section,detailZoomed,query:findInput.value,hit,match:results[hit]?.id,openedMatch,find:!findBar.hidden,
      galleryTop,galleryOrigin,routePosition,beforeDrawer,drawerTop:drawer?.querySelector('.rt-pane')?.scrollTop||0,
      media:item?.id,fingerprint:item?.fingerprint,time:player?.currentTime??times.get(node?.id)??0};
  }
  const cards=new Map(),times=new Map();
  const overview=()=>k<.76;
  const vertical=scale=>Math.max(scale,.36);
  const tone=i=>i.tone?'var(--git-'+i.tone+',#31736c)':'var(--orange)';
  function storage(k,v){
    try{if(v!==undefined)localStorage.setItem('routes.'+k,String(v));return localStorage.getItem('routes.'+k)}catch{return null}
  }
  function picture(parent,src,alt,cls=''){
    const p=el(parent,'div','rt-art '+cls);
    const fallback=()=>{p.replaceChildren();icon(p,'photo');el(p,'span','','暂无预览')};
    if(!available(src)){fallback();return p}
    const img=el(p,'img');img.alt=alt;img.loading='lazy';img.decoding='async';img.onerror=fallback;img.src=src;
    return p
  }
  function thumbnail(parent,n,src){
    if(n.commit){
      const card=el(parent,'div','rt-art rt-commit-preview');
      const item=el(card,'div','rt-commit-rev');icon(item,'history');
      el(item,'span','',n.version.slice(0,8));
      const title=el(card,'div','rt-commit-count',n.id!==project.current&&n.branch?n.branch:n.changes+' 个文件变动');
      title.title=n.branch||'';
      el(card,'div','rt-commit-file',n.files[0]?.path||'没有文件更改');
      return card
    }
    const m=mediaOf(n)[0];
    if(!available(src)&&['video','audio'].includes(m?.type)){
      const art=el(parent,'div','rt-art rt-media-art');
      icon(art,m.type==='video'?'film':'sound');
      const info=[m.duration?Math.floor(m.duration/60)+':'+String(Math.floor(m.duration%60)).padStart(2,'0'):null,
        m.vfr?'可变帧率':m.fps?Number(m.fps.toFixed(2))+' fps':null].filter(Boolean);
      el(art,'span','',info.join(' · ')||(m.type==='video'?'视频':'音频'));
      return art
    }
    if(available(src)||!n.deferred&&!n.unavailable&&m?.type!=='text')return picture(parent,src,title(n));
    const art=el(parent,'div','rt-art rt-document');
    const name=m?.label||n.files?.[0]?.name||title(n);
    const ext=name.match(/\.([a-z0-9]{1,8})$/i)?.[1]?.toUpperCase();
    art.setAttribute('aria-hidden','true');
    if(n.deferred&&!m){
      art.classList.add('rt-delayed');
      const badge=el(art,'span','rt-kind');
      icon(badge,'doc');el(badge,'span','',ext||'文件');
      el(art,'span','rt-load-hint','选择后载入');
      return art
    }
    const sheet=el(art,'div','rt-paper');
    const kind=el(sheet,'div','rt-paper-type');
    icon(kind,'doc');el(kind,'span','',ext||'文稿');
    if(m?.type==='text'){
      const text=m.text.trim().slice(0,300);
      const heading=text.match(/^#{1,6}\s+([^\r\n]+)/);
      if(heading)el(sheet,'div','rt-paper-title',heading[1]);
      el(sheet,'div','rt-paper-lines',heading?text.slice(heading[0].length).trim():text||'空文稿');
    }else{
      el(sheet,'div','rt-paper-lines',n.deferred?'选择后载入':'无法预览，请核对原件')
    }
    return art
  }
  function hideMenu(){menu?.remove();menu=null;menuOwner=null}
  function options(button,actions){
    const prior=menuOwner;hideMenu();if(prior===button)return;
    menuOwner=button;
    const r=button.getBoundingClientRect(),bounds=root.getBoundingClientRect();
    const box=el(root,'div','rt-menu');menu=box;box.setAttribute('role','group');
    for(const [name,action,g] of actions.filter(x=>x[1])){
      btn(box,name,()=>{hideMenu();action()},g,'rt-action')
    }
    box.style.left=clamp(r.right-bounds.left-box.offsetWidth,8,bounds.width-box.offsetWidth-8)+'px';
    box.style.top=clamp(r.bottom-bounds.top+5,6,bounds.height-box.offsetHeight-8)+'px';
    box.querySelector('button')?.focus()
  }
  function visible(){return root?.isConnected&&!host.inert&&!root.closest('[hidden]')&&!root.inert&&root.offsetWidth>0}

  function curve(i,j){
    const a=overview()?i.x:i.rightEdge(),b=overview()?j.x:j.leftEdge();
    if(i.y===j.y)return 'M'+a+' '+i.y+'H'+b;
    // 弯道从两列的留白间通过，不穿过标题与时间。
    const start=i.workspace&&!i.card&&!overview()?Math.min(b-18,a+i.w*.46):a;
    const end=j.workspace&&!j.card&&!overview()?Math.max(start+18,b-j.w*.46):b;
    const mid=(start+end)/2;
    return 'M'+a+' '+i.y+'H'+start+'C'+mid+' '+i.y+' '+mid+' '+j.y+' '+end+' '+j.y+'H'+b
  }
  function drawTracks(){
    const grouped=new Map();
    for(const {from,to,hot} of layout.links){
      const dashed=to.n.inferred||to.n.branch==='历史线索';
      const key=[to.tone,hot,!!dashed].join('/');
      if(!grouped.has(key))grouped.set(key,{to,hot,dashed,paths:[]});
      grouped.get(key).paths.push(curve(from,to))
    }
    lines.replaceChildren();
    for(const {to,hot,dashed,paths} of grouped.values()){
      const track=svg(lines,'path',{d:paths.join(' '),class:'rt-track'+(hot?' rt-active':'')});
      if(to.tone&&!hot)track.setAttribute('style','stroke:'+tone(to)+';opacity:.66');
      if(dashed)track.setAttribute('stroke-dasharray','6 5')
    }
  }
  function shortTime(n,clock=false){
    if(!n.time)return '';
    const d=new Date(n.time*1000);
    const pair=i=>String(i).padStart(2,'0');
    if(!Number.isFinite(d.valueOf()))return '';
    const day=d.getFullYear()===currentYear?(d.getMonth()+1)+'月'+d.getDate()+'日':
      d.getFullYear()+'.'+pair(d.getMonth()+1)+'.'+pair(d.getDate());
    return day+(clock?' '+pair(d.getHours())+':'+pair(d.getMinutes()):'')
  }
  function commitCard(b,i){
    const n=i.n,head=el(b,'div','rt-ref');
    icon(head,'branch');
    const branch=refLabel.set(el(head,'strong','rt-nowrap'),n.branch||'分支');
    branch.title=n.branch||'';
    if(i.current)el(head,'span','rt-now','当前版本');
    const title=el(b,'div','rt-title',label(n));title.title=label(n);
    const meta=el(b,'div','rt-stamp');
    el(meta,'span','rt-nowrap',[shortTime(n),n.ai&&n.ai!=='未署名'?n.ai:null].filter(Boolean).join(' · '));
    el(meta,'code','',n.id.slice(0,8));
    if(i.current){
      const footer=el(b,'div','rt-summary-line');
      icon(footer,'doc');
      el(footer,'span','rt-nowrap',n.changes+' 个文件变动');
      if(n.tasks?.length)el(footer,'span','rt-nowrap',n.tasks.length+' 项任务');
    }
    b.classList.add('rt-commit-preview');
  }
  function playMark(p){const b=el(p,'span','rt-play');icon(b,'play')}
  function makeCard(i,b){
    const {n}=i,flag=n.flag||'',selected=node?.id===n.id;
    if(b)b.replaceChildren();else b=el(nodes,'button');
    b.className='rt-spot '+(i.card?'rt-card':'rt-simple');
    b._media=n.media?.[0];b._cover=poster(n);b._missing=n.unavailable;b._deferred=n.deferred;
    i.image=b._cover;i.video=n.media?.some(m=>m.type==='video');
    b.type='button';b.dataset.id=n.id;
    b.setAttribute('aria-label',title(n)+(flag?' · '+flag:''));
    b.setAttribute('aria-pressed',String(selected));
    b.style.cssText='left:'+i.x+'px;top:'+i.y+'px;width:'+i.w+'px';
    b.style.setProperty('--rt-tone',tone(i));
    b.title=[title(n),flag,n.time&&formatTime(n.time),n.version].filter(Boolean).join(' · ');
    b.classList.toggle('rt-live',!!i.current);b.classList.toggle('rt-mainpath',i.hot);
    if(i.card&&n.commit){
      commitCard(b,i)
    }else if(i.card){
      const featured=i.current;
      if(featured){
        const head=el(b,'div','rt-cardhead');
        const name=el(head,'strong','rt-nowrap',n.group||(n.commit?n.branch:n.branch?.split('-').at(-1))||label(n));
        icon(head,'pin');head.prepend(head.lastChild);
        if(flag||project.status)el(head,'span','rt-tag'+(pauseFlag(flag||project.status)?' rt-wait':''),flag||project.status);
        name.title=n.branch||'';
      }
      const p=thumbnail(b,n,i.image);
      if(i.video)playMark(p);
      const caption=el(b,'div','rt-cap');
      el(caption,'strong','rt-nowrap',label(n));
      if(!featured&&flag){
        const f=el(caption,'span','rt-smallflag');if(pauseFlag(flag))icon(f,'pause');el(f,'span','rt-nowrap',flag);
      }
    }else if(i.workspace){
      b.classList.add('rt-step');
      if(n.milestone)b.classList.add('rt-milestone');
      const above=el(b,'span','rt-above');
      if(!n.commit&&i.image)picture(above,i.image,title(n),'rt-tiny-art');
      else if(n.liveText&&n.media?.[0]?.text){
        const heading=n.media[0].text.match(/^\s*#{1,6}\s+([^\r\n]+)/)?.[1];
        if(heading&&heading!==label(n))el(above,'strong','rt-text-title rt-nowrap',heading)
      }
      if(n.milestone){
        const tag=el(above,'span','rt-label-tag');
        icon(tag,'flag');el(tag,'strong','rt-nowrap',flag||label(n));
      }
      const c=el(b,'span','rt-dot');
      if(n.state==='run'||n.pending)c.classList.add('rt-working');
      el(above,'span','rt-caption',label(n));
      const date=el(b,'span','rt-when');
      el(date,'span','rt-nowrap',[shortTime(n,!n.commit),n.commit&&n.ai!=='未署名'?n.ai:''].filter(Boolean).join(' · '));
      if(n.tasks?.length){
        const tasks=el(date,'span','rt-task-count',n.tasks.length);
        tasks.title=n.tasks.length+' 项关联任务'
      }
    }else{
      const c=el(b,'span','rt-dot');
      if(n.milestone){
        b.classList.add('rt-milestone');
        const fl=el(b,'span','rt-flabel');
        icon(fl,'flag');el(fl,'strong','rt-nowrap',flag||label(n));
        if(i.foot){
          const thumb=el(b,'span','rt-foot');
          picture(thumb,i.image,title(n));
          el(thumb,'strong','rt-nowrap',label(n)===flag?(n.branch||'主线'):label(n));
        }else if(flag&&flag!==label(n))el(b,'span','rt-caption',label(n))
      }else{
        el(b,'span','rt-caption',label(n));
        if(n.state==='run'||n.pending)c.classList.add('rt-working');
        if(i.image)picture(b,i.image,title(n),'rt-extra')
      }
    }
    const meta=[n.version,n.time?formatTime(n.time):''].filter(Boolean).join(' · ');
    if(meta&&!i.workspace)el(b,'small','rt-date rt-nowrap',meta);
    b.onclick=e=>pick(n,e.ctrlKey||e.shiftKey);
    b.oncontextmenu=e=>{e.preventDefault();e.stopPropagation();nodeOptions(b,n)};
    b.ondblclick=()=>showPreview(n);
    b.onfocus=()=>{if(b.matches(':focus-visible'))center(i,false)};
    return b
  }
  function nodeOptions(b,n){
    options(b,[
      ['版本详情',()=>pick(n),'history'],[n.commit?'在 Git 历史中定位':'打开预览',()=>n.commit?execute(ctx.git,project,n):showPreview(n),'expand'],
      ['与所选版本对比',ctx.compare&&node&&node!==n&&routePairPlan(project,node,n,medIndex)?()=>compare(node,n):null,'compare'],
      ['设为当前方向',ctx.selectRoute&&!n.commit&&n.id!==project.current?()=>execute(ctx.selectRoute,project,n):null,'pin'],
      ['项目档案',ctx.archive?()=>execute(ctx.archive,project):null,'book'],
      ['备份与恢复',ctx.protect?()=>execute(ctx.protect,project):null,'shield']
    ])
  }
  function mapBitmap(d,theme){
    const r=map.getBoundingClientRect(),w=r.width,h=r.height;
    if(!w||!h||!layout.items.length)return null;
    const base=document.createElement('canvas');
    base.width=map.width=Math.round(w*d);base.height=map.height=Math.round(h*d);
    const context=base.getContext('2d');
    context.setTransform(d,0,0,d,0,0);
    const style=typeof getComputedStyle==='function'?getComputedStyle(map):null;
    const color=(name,defaultValue)=>style?.getPropertyValue(name).trim()||defaultValue;
    const accent=color('--vc-accent','#b4471e');
    const colors=Array.from({length:7},(_,i)=>color('--git-'+i,accent));
    const B=layout.bounds,scale=Math.min((w-23)/Math.max(B.w,1),(h-18)/Math.max(B.h,1));
    const ox=(w-B.w*scale)/2-B.x0*scale,oy=(h-B.h*scale)/2-B.y0*scale;
    const px=i=>ox+i.x*scale,py=i=>oy+i.y*scale;
    context.lineWidth=1.4;
    for(const {from:a,to:b,hot} of layout.links){
      const m=(px(a)+px(b))/2;
      context.strokeStyle=hot?accent:b.tone?colors[b.tone]:'#b3ada5';
      context.beginPath();context.moveTo(px(a),py(a));context.bezierCurveTo(m,py(a),m,py(b),px(b),py(b));context.stroke()
    }
    const crowded=layout.items.length>w/5;
    for(const item of layout.items){
      if(crowded&&!item.card&&!item.n.milestone)continue;
      context.strokeStyle=item.hot?accent:item.tone?colors[item.tone]:'#a29a90';
      context.fillStyle='#fffcf7';
      context.beginPath();
      if(item.card)context.roundRect(px(item)-6,py(item)-4,12,8,2);
      else context.arc(px(item),py(item),item.n.milestone?3:2,0,Math.PI*2);
      context.fill();context.stroke()
    }
    return {base,w,h,layout,d,theme,ox,oy,scale,accent}
  }
  function minimap(){
    if(typeof canvasSettings!=='undefined'&&!canvasSettings.current.map)return;
    const d=Math.min(2,devicePixelRatio||1),theme=document.documentElement?.dataset.accent;
    let bg=map._geometry;
    if(!bg||bg.layout!==layout||bg.d!==d||bg.theme!==theme)bg=map._geometry=mapBitmap(d,theme);
    if(!bg)return;
    const {base,w,h,ox,oy,scale,accent}=bg,c=map.getContext('2d');
    c.setTransform(1,0,0,1,0,0);c.clearRect(0,0,base.width,base.height);c.drawImage(base,0,0);
    c.setTransform(d,0,0,d,0,0);
    const vw=stageWidth*scale/k,vh=stageHeight*scale/vertical(k);
    if(vw<w-10||vh<h-8){
      const fw=clamp(vw,9,w-6),fh=clamp(vh,12,h-6);
      const left=clamp(ox+(stageWidth/2-x)*scale/k-fw/2,3,w-3-fw);
      const top=clamp(oy+(stageHeight/2-y)*scale/vertical(k)-fh/2,3,h-3-fh);
      c.strokeStyle=accent;c.fillStyle=accent;c.lineWidth=1.35;
      c.globalAlpha=.09;c.fillRect(left,top,fw,fh);c.globalAlpha=.92;c.strokeRect(left,top,fw,fh);c.globalAlpha=1
    }
    const selected=layout.byId.get(node?.id);
    if(selected){
      const cx=ox+selected.x*scale,cy=oy+selected.y*scale;
      for(const [radius,color] of [[4.6,'#fffefa'],[3,accent]]){
        c.fillStyle=color;c.beginPath();c.arc(cx,cy,radius,0,2*Math.PI);c.fill()
      }
    }
  }
  function manual(){
    beforeDrawer=null;autoFit=false;hideMenu()
  }
  function mapSeek(ev){
    if(!map._geometry)return;
    const {ox,oy,scale}=map._geometry,r=map.getBoundingClientRect();
    const B=layout.bounds,ky=vertical(k);
    const u=clamp((ev.clientX-r.left-ox)/scale,B.x0,B.x1);
    const v=clamp((ev.clientY-r.top-oy)/scale,B.y0,B.y1);
    // 地图中很窄的单行或稀疏的分支，始终落到有内容的一行。
    let near=null,dist=Infinity;
    for(const item of layout.items){
      const dx=Math.max(0,Math.abs(item.x-u)*k-stageWidth*.38);
      const dy=Math.abs(item.y-v)*ky;
      const score=dx*dx+dy*dy;
      if(score<dist){near=item;dist=score}
    }
    if(!near)return;
    manual();
    x=stageWidth/2-clamp(u*k,near.x*k-stageWidth*.38,near.x*k+stageWidth*.38);
    y=(stageHeight-46)/2-near.y*ky;paint()
  }
  function paint(){
    if(renderId)return;
    renderId=requestAnimationFrame(()=>{renderId=0;if(stage?.isConnected&&view==='route')draw()})
  }
  let summaryGroups=null,summaryScale=0,summaryNode=null,summaryLayer;
  function drawOverview(valid,left,right,top,bottom){
    if(!summaryGroups||summaryScale!==k||summaryNode!==node){
      summaryGroups=routeGroups(layout,k,node?.id);
      summaryScale=k;summaryNode=node;
    }
    for(const [index,g] of summaryGroups.entries()){
      const i=g.point;
      if(g.x<left||g.x>right||i.y<top||i.y>bottom)continue;
      const {current,selected}=g;
      const id=g.list[0].id;
      valid.add(id);
      let b=cards.get(id);
      if(!b){
        b=el(summaryLayer,'button','rt-cluster');b.type='button';cards.set(id,b)
      }
      const next=summaryGroups[index+1],prev=summaryGroups[index-1];
      const room=Math.min(120,prev?.point.lane===i.lane?(g.x-prev.x)*k-8:120,next?.point.lane===i.lane?(next.x-g.x)*k-8:120);
      const count=g.list.length;
      const name=current?'当前版本':selected?'所选版本':i.n.flag||g.branch||'';
      const compact=room<110;
      const compactName=current?'当前':selected?'所选':name;
      const day=shortTime(i.n);
      const context=(compact?compactName:name)||day.replace('月','/').replace('日','')||label(i.n);
      const text=count===1?name||label(i.n):context+' · '+count+' 版';
      const stamp=[i.id,text,room,k,selected,search].join('|');
      if(b._stamp===stamp)continue;
      b._stamp=stamp;b.textContent=text;
      b.classList.toggle('rt-over-current',current);
      b.classList.toggle('rt-hit',!!search&&g.list.some(j=>matching.has(j.n)));
      b.setAttribute('aria-pressed',String(selected));
      b.setAttribute('aria-label',text+'，放大查看');
      b.title=(g.branch?g.branch+' · ':'')+g.list.slice(0,8).map(j=>title(j.n)).join('、')+(count>8?'等 '+count+' 版':'');
      b.onclick=()=>{manual();k=1;center(i,true)};
      b.style.cssText='left:'+Math.round(g.x*k)+'px;top:'+Math.round(i.y*vertical(k))+'px;--rt-tone:'+tone(i)+';max-width:'+Math.max(36,Math.floor(room))+'px';
    }
  }
  function draw(){
    const width=stageWidth,height=stageHeight,ky=vertical(k);
    const left=(-x-300)/k,right=(width-x+300)/k,top=(-y-260)/ky,bottom=(height-y+260)/ky;
    const far=overview();
    layer.style.transform='translate('+x+'px,'+y+'px) scale('+k+','+ky+')';
    // 标签在屏幕坐标中绘制。超长路线压缩到几个百分点时，避免反向放大的文字模糊。
    if(far)summaryLayer.style.transform='translate('+Math.round(x)+'px,'+Math.round(y)+'px)';
    stage.style.setProperty('--rt-step',Math.max(16,k*21)+'px');
    if(far)stage.style.setProperty('--rt-weight',1.8/ky+'px');
    stage.style.backgroundPosition=x+'px '+y+'px';
    root.classList.toggle('rt-detail',k>1.36);root.classList.toggle('rt-far',far);
    const phaseNow=far?2:1;
    if(phase!==phaseNow){
      nodes.replaceChildren();summaryLayer.replaceChildren();cards.clear();phase=phaseNow;
      drawTracks()
    }
    const valid=new Set();
    if(far)drawOverview(valid,left,right,top,bottom);
    else for(const item of layout.items){
      if(item.x<left||item.x>right||item.y<top||item.y>bottom)continue;
      let b=cards.get(item.id);
      if(!b){b=makeCard(item);cards.set(item.id,b)}
      else if(b._media!==item.n.media?.[0]||b._cover!==poster(item.n)||b._missing!==item.n.unavailable||b._deferred!==item.n.deferred)makeCard(item,b);
      const pressed=item.id===node?.id;
      if(b._selected!==pressed){b.setAttribute('aria-pressed',String(pressed));b._selected=pressed}
      b.classList.toggle('rt-hit',matching.has(item.n));
      b.classList.toggle('rt-match',item.n===results[hit]);
      valid.add(item.id)
    }
    for(const [id,b] of cards)if(!valid.has(id)){b.remove();cards.delete(id)}
    const scale=k<.01?'<1%':Math.round(k*100)+'%';
    if(zoomText.textContent!==scale)zoomText.textContent=scale;
    zoomIn.disabled=k>=2.5;zoomOut.disabled=k<=.12;
    minimap()
  }
  function center(item,always){
    if(!item)return;
    const X=item.x*k+x,Y=item.y*vertical(k)+y,w=stage.clientWidth,h=stage.clientHeight;
    const dx=Math.min(w/2,item.w*k/2+12),dy=Math.min(h/2,item.h*vertical(k)/2+10);
    if(always||X<dx||X>w-dx||Y<dy||Y>h-dy-62){
      x=Math.round(w/2-item.x*k);y=Math.round((h-46)/2-item.y*vertical(k));paint()
    }
  }
  function zoom(target,cx=stage.clientWidth/2,cy=stage.clientHeight/2){
    manual();const v=clamp(target,Math.min(k,.12),2.5);
    x=cx-(cx-x)*v/k;y=cy-(cy-y)*vertical(v)/vertical(k);k=v;
    hideMenu();paint()
  }
  function fit(all=false){
    beforeDrawer=null;
    const w=stage.clientWidth,h=stage.clientHeight,b=layout.bounds;
    if(!w||!h)return;
    if(layout.workspace){
      ({x,y,k}=routeFrame(layout,w,h,node?.id,all));
      autoFit=all?'all':true;paint();return
    }
    const compact=root.classList.contains('rt-compact');
    k=clamp(Math.min((w-48)/Math.max(b.w,1),(h-94)/Math.max(b.h,1)),.12,compact ? .94 : 1);
    x=(w-b.w*k)/2-b.x0*k;y=(h-35-b.h*k)/2-b.y0*k;
    autoFit=true;
    if(k===.12&&b.w*k>w)center(layout.byId.get(node?.id)||layout.current,true);
    paint()
  }
  function measure(immediate=false){
    const width=stage?.clientWidth,height=stage?.clientHeight;
    if(!width||!height||view!=='route')return;
    const compact=!!node||width<840;
    root.classList.toggle('rt-compact',compact);
    if(layout&&layout.compact===compact&&width===stageWidth&&height===stageHeight&&!restorePosition){
      if(node&&!overview())center(layout.byId.get(node.id),false);
      paint();return
    }
    const first=!layout;
    const before=layout&&!autoFit&&!restorePosition?camera():null;
    stageWidth=width;stageHeight=height;
    layout=routeGraph(project,width,height,compact);
    summaryGroups=null;
    // 节点与线在 draw 的同一次更新中替换，等待重排时保留上一帧。
    phase=0;
    if(restorePosition){
      const target=restorePosition;restorePosition=null;
      if(target.all)fit(true);
      else{
        ({x,y,k}=restoreRouteAnchor(layout,target,width,height));autoFit=false;paint()
      }
    }else if(autoFit||!before)fit(autoFit==='all');
    else{
      ({x,y,k}=restoreRouteAnchor(layout,before,width,height));
      if(node)center(layout.byId.get(node.id),false);
      paint()
    }
    if((first||immediate)&&stage.isConnected){
      if(renderId)cancelAnimationFrame(renderId);
      renderId=0;draw()
    }
  }
  function matches(n){
    return [title(n),label(n),n.summary,n.ai,n.branch,n.version,n.flag,...(n.refs||[]),...(n.files||[]).map(f=>f.path)]
      .some(v=>String(v||'').toLocaleLowerCase().includes(search))
  }
  const canShow=n=>poster(n)||mediaOf(n).length||n.deferred||n.unavailable;
  const ordered=()=>project.demo===false?project.versions.slice().reverse():project.versions;
  function countResults(){
    findCount.textContent=search?(results.length?(hit+1)+'/'+results.length:'无匹配'):'';
    prevHit.disabled=nextHit.disabled=results.length<2
  }
  function updateResults(savedId){
    search=findInput.value.trim().toLocaleLowerCase();
    results=search?ordered().filter(n=>(view!=='gallery'||canShow(n))&&matches(n)):[];
    matching.clear();for(const n of results)matching.add(n);
    hit=Math.max(0,results.findIndex(n=>n.id===savedId));
    if(!savedId||results[hit]?.id!==savedId)openedMatch=false;
    countResults()
  }
  function revealMatch(){
    const n=results[hit];
    if(view==='gallery'){
      const active=sheet.querySelector('.rt-product.rt-match');
      if(active)active.scrollIntoView({block:'nearest',inline:'nearest'});
      return
    }
    if(n&&layout){
      if(k<1)k=1;
      manual();center(layout.byId.get(n.id),true)
    }
    paint()
  }
  function changeSearch(){
    updateResults(null);
    if(view==='gallery')gallery({reveal:!search});
    revealMatch()
  }
  function seek(step){
    if(!results.length)return;
    hit=(hit+step+results.length)%results.length;
    countResults();
    const next=results[hit];
    openedMatch=true;
    if(node!==next)pick(next);
    else if(view==='gallery')gallery();
    revealMatch();
    findInput.focus({preventScroll:true})
  }
  function focusSearch(early){
    if(!visible()||!findBar)return;
    findBar.hidden=false;findInput.focus({preventScroll:true});
    if(early?.edited){
      findInput.value=early.value;changeSearch();
      if(early.open)seek(0);
      findInput.setSelectionRange(early.start,early.end)
    }else findInput.select()
  }
  function cancelSearch(){findInput.value='';findBar.hidden=true;changeSearch();if(view==='route')stage?.focus({preventScroll:true})}
  function graph(){
    resize?.disconnect();clearGallery();cards.clear();sheet.replaceChildren();layout=null;
    const content=el(sheet,'div','rt-stage');stage=content;stage.tabIndex=0;stage.setAttribute('aria-label','发展路线，可拖动和缩放。左右键沿线查看，上下键切换路线。');
    layer=el(content,'div','rt-layer');lines=svg(layer,'svg',{class:'rt-lines',width:1,height:1,'aria-hidden':true});
    nodes=el(layer,'div','rt-nodes');
    summaryLayer=el(content,'div','rt-overview');
    const toolbar=el(content,'div','rt-toolbar');
    if(project.commitRoute&&project.partial){
      const all=btn(content,'查看完整 Git 历史',()=>execute(ctx.git,project),null,'rt-history-link');
      all.title='画布只展示近期的主要版本。点击进入 Git 历史查看全部分支和合并关系。';
      icon(all,'history')
    }
    zoomOut=ib(toolbar,'缩小','minus',()=>zoom(k/1.16));
    zoomText=btn(toolbar,'100%',()=>zoom(1),null,'rt-percent');zoomText.title='恢复 100%';
    zoomIn=ib(toolbar,'放大','plus',()=>zoom(k*1.16));
    ib(toolbar,'适应窗口','fit',()=>fit(true));
    ib(toolbar,'定位当前版本','target',()=>{
      manual();k=1;
      if(node&&node!==layout.current?.n)pick(layout.current.n);
      center(layout.current,true)
    });
    map=el(content,'canvas','rt-map');map.setAttribute('aria-label','小地图，点击定位');
    map.onpointerdown=e=>{e.stopPropagation();if(e.button!==0)return;map.setPointerCapture(e.pointerId);mapSeek(e)};
    map.onpointermove=e=>{if(map.hasPointerCapture(e.pointerId))mapSeek(e)};
    content.onwheel=e=>{
      e.preventDefault();if(drag)return;
      const unit=e.deltaMode===1?16:e.deltaMode===2?stageHeight:1;
      if(e.shiftKey||!e.ctrlKey&&Math.abs(e.deltaX)>Math.abs(e.deltaY)){
        const horizontal=e.deltaX||e.deltaY;
        manual();x-=horizontal*unit;paint();return
      }
      const r=content.getBoundingClientRect();
      zoom(k*Math.exp(-clamp(e.deltaY*unit,-180,180)*.0017),e.clientX-r.left,e.clientY-r.top)
    };
    let suppress=false;
    content.onpointerdown=e=>{
      if(drag||![0,1].includes(e.button)||e.target.closest('canvas,.rt-toolbar,.rt-history-link'))return;
      const spot=e.target.closest('.rt-spot,.rt-cluster');
      suppress=false;
      if(!spot)content.focus({preventScroll:true});
      if(e.button===1)e.preventDefault();
      (spot||content).setPointerCapture(e.pointerId);
      drag={id:e.pointerId,spot,button:e.button,px:e.clientX,py:e.clientY,x,y,moving:false}
    };
    content.onpointermove=e=>{
      if(!drag||drag.id!==e.pointerId)return;
      const dx=e.clientX-drag.px,dy=e.clientY-drag.py;
      if(!drag.moving){
        if(Math.hypot(dx,dy)<5)return;
        drag.moving=true;suppress=true;content.setPointerCapture(e.pointerId);
        manual();content.classList.add('rt-drag')
      }
      x=drag.x+dx;y=drag.y+dy;paint()
    };
    function end(e){
      if(!drag||drag.id!==e.pointerId)return;
      if(e.type==='lostpointercapture'&&drag.moving&&e.target!==content)return;
      const done=drag;drag=null;content.classList.remove('rt-drag');
      if(e.type==='pointerup'&&!done.moving&&!done.spot&&!done.button&&node)dismiss()
    }
    content.onpointerup=content.onpointercancel=content.onlostpointercapture=end;
    content.addEventListener?.('click',e=>{
      if(suppress&&e.detail){e.preventDefault();e.stopImmediatePropagation();suppress=false}
    },true);
    resize=new ResizeObserver(()=>{if(stage===content&&view==='route')measure()});resize.observe(content);
    measure()
  }
  function clearGallery(){
    galleryPage=gridQuery=lastProduct=lastMatch=null;gridRows=[];products.clear()
  }
  function refreshProduct(n){
    const b=products.get(n.id);
    if(!b||b._item!==n)return;
    const m=mediaOf(n)[0],cover=poster(n)||mediaOf(n).find(x=>x.type==='image')?.url;
    if(b._drawn&&b._cover===cover&&b._media===m&&b._deferred===n.deferred&&b._missing===n.unavailable)return;
    b._drawn=true;b._cover=cover;b._media=m;b._deferred=n.deferred;b._missing=n.unavailable;
    b.replaceChildren();
    const img=thumbnail(b,n,cover);if(mediaOf(n).some(v=>v.type==='video'))playMark(img);
    el(b,'strong','rt-nowrap',title(n));
    const meta=el(b,'span','rt-producttime');
    el(meta,'span','rt-nowrap',formatTime(n.time));
    const size=n.files?.[0]?.size;
    if(Number.isSafeInteger(size)&&size>=0){
      const text=size<1024?size+' B':size<1048576?Math.ceil(size/1024)+' KiB':Number((size/1048576).toFixed(1))+' MiB';
      el(meta,'span','rt-file-size',text)
    }
  }
  function product(n){
    let b=products.get(n.id);
    if(!b){
      b=btn(null,null,e=>pick(n,e.ctrlKey||e.shiftKey),null,'rt-product');
      products.set(n.id,b);b._item=n;
      b.dataset.id=n.id;b.type='button';b.title=title(n);
      b.setAttribute('aria-label',title(n)+' · '+formatTime(n.time));
      b.oncontextmenu=e=>{e.preventDefault();nodeOptions(b,n)};
      b.ondblclick=()=>showPreview(n)
    }
    refreshProduct(n);
    return b
  }
  function revealProduct(b){
    const page=galleryPage;
    if(!page||!b||!b.isConnected||!page.clientHeight||detailZoomed)return;
    const y=b.offsetTop,h=b.offsetHeight,top=page.scrollTop,space=page.clientHeight;
    if(y<top+12||h>=space-24)page.scrollTop=Math.max(0,y-12);
    else if(y+h>top+space-12)page.scrollTop=y+h-space+12
  }
  function gallery({reveal=false}={}){
    if(!galleryPage){
      resize?.disconnect();sheet.replaceChildren();cards.clear();
      const page=galleryPage=el(sheet,'div','rt-gallery');
      page.setAttribute('aria-label','成果版本');
      gridQuery=null;
      resize=new ResizeObserver(()=>{
        if(page===galleryPage&&view==='gallery'&&lastProduct)revealProduct(lastProduct)
      });
      resize.observe(page)
    }
    // 切换详情、读取文稿和移动焦点均保留已有按钮。只在项目或筛选变化时重排列。
    if(gridQuery!==search){
      const initial=gridQuery===null;
      gridQuery=search;
      gridRows=ordered().filter(n=>canShow(n)&&(!search||matching.has(n)));
      const page=galleryPage;
      const list=gridRows.map(n=>{
        const button=product(n);button.tabIndex=-1;
        button.setAttribute('aria-pressed','false');button.classList.remove('rt-match');
        return button
      });
      page.replaceChildren(...list);
      if(!list.length)el(page,'p','rt-empty',search?'没有匹配的成果。':'这里还没有可预览的成果。');
      page.scrollTop=initial?galleryTop:0
    }
    const selected=node&&(!search||matching.has(node))?products.get(node.id):null;
    const current=products.get(results[hit]?.id);
    if(lastProduct&&lastProduct!==selected)lastProduct.setAttribute('aria-pressed','false');
    if(lastMatch&&lastMatch!==current)lastMatch.classList.remove('rt-match');
    selected?.setAttribute('aria-pressed','true');current?.classList.add('rt-match');
    lastMatch=current;lastProduct=selected;
    const focus=selected||current||products.get(gridRows[0]?.id);
    if(focus){
      const prev=galleryPage.querySelector('.rt-product[tabindex="0"]');
      if(prev&&prev!==focus)prev.tabIndex=-1;
      focus.tabIndex=0
    }
    if(reveal)revealProduct(selected)
  }
  function galleryKey(e){
    if(!galleryPage||!gridRows.length||e.ctrlKey||e.altKey||e.metaKey||detailZoomed)return false;
    const focused=e.target.closest?.('.rt-product');
    if(!focused&&e.target!==document.body&&e.target!==galleryPage)return false;
    const dir=e.key;
    if(!['ArrowLeft','ArrowRight','ArrowUp','ArrowDown','Home','End'].includes(dir))return false;
    const current=gridRows.indexOf(focused?focused._item:node);
    const first=products.get(gridRows[0].id);
    let columns=1;
    while(columns<gridRows.length&&products.get(gridRows[columns].id).offsetTop===first.offsetTop)columns++;
    const step={ArrowLeft:-1,ArrowRight:1,ArrowUp:-columns,ArrowDown:columns};
    const index=dir==='End'?gridRows.length-1:dir==='Home'||current<0?0:clamp(current+step[dir],0,gridRows.length-1);
    e.preventDefault();e.stopImmediatePropagation();
    const n=gridRows[index],button=products.get(n.id);
    if(node&&node!==n)pick(n);
    if(focused&&focused!==button)focused.tabIndex=-1;
    button.tabIndex=0;button.focus({preventScroll:true});revealProduct(button);
    return true
  }

function release(){
    if(!player)return;
    if(Number.isFinite(player.currentTime)&&player.readyState>0)times.set(watchKey,player.currentTime);
    player.pause();player.removeAttribute('src');player.onerror=null;player.load();player=null
  }
  async function compare(n,other){
    const p=project,index=medIndex,plan=routePairPlan(p,n,other,index);
    if(!plan)return say('这两个节点没有同类可预览成果，请选择其他版本。');
    if(pairing?.target===plan.target)return;
    pairing=plan;
    const valid=()=>pairing===plan&&n===node&&p===project&&medIndex===index&&visible();
    const failed=v=>say('无法读取「'+title(v)+'」，请核对原件或另选一份对比。');
    try{
      for(const v of new Set([n,plan.target])){
        if(mediaOf(v).some(m=>m.type===plan.type&&(m.url||m.text!=null)))continue;
        if(!ctx.loadMedia||!v.deferred&&!v.unavailable)return failed(v);
        let loaded;
        try{loaded=await ctx.loadMedia(p,v)}catch{}
        if(project===p&&view==='gallery')refreshProduct(v);
        if(!valid())return;
        if(!loaded)return failed(v)
      }
    }finally{if(pairing===plan)pairing=null}
    const pair=routePairs(p,n,other,index,plan);
    if(!pair)return say('这两个节点没有同类可预览成果，请选择其他版本。');
    const seconds=player?.currentTime||times.get(n.id)||0;
    player?.pause();
    const versions=pair.all.map(m=>({...m,start:seconds}));
    return execute(ctx.compare,project,versions,pair.a,pair.b,seconds)
  }
  function resume(seconds,positions){
    if(!player)return;
    const source=node?.media?.[medIndex];
    if(positions)seconds=positions.find(p=>p.nodeId===node?.id&&p.mediaId===source?.id&&p.fingerprint===source?.fingerprint)?.time;
    if(!Number.isFinite(seconds)||seconds<0)return;
    const target=Math.min(player.duration||Infinity,seconds);
    player.currentTime=source?.frameTimes?.length?comparisonTools.decodeAt(source,target,player.duration||source.duration):target;
    times.set(watchKey,player.currentTime)
  }
  function mediaDetails(wrap,n,m,offset=0,autoplay=false){
    if(!m||!available(m.url)&&m.type!=='text'){
      const p=picture(wrap,poster(n),title(n));
      if(p.querySelector('img'))ib(p,'放大查看','expand',()=>showPreview(n));
      return
    }
    if(m.type==='text'){
      el(wrap,'pre','rt-text',m.text??'暂无文本预览。');
      if(m.truncated)el(wrap,'p','rt-summary','预览仅显示文稿开头，完整内容请查看原文件。');
      return
    }
    if(m.type==='image'){
      const p=picture(wrap,m.url,title(n));
      ib(p,'放大查看','expand',()=>showPreview(n));p.ondblclick=()=>showPreview(n);return
    }
    if(m.type==='audio'){
      if(poster(n))picture(wrap,poster(n),title(n));
      player=el(wrap,'audio','rt-audio');player.controls=true;player.src=m.url;
      if(typeof canvasSettings!=='undefined'){player.muted=canvasSettings.current.muted;player.defaultPlaybackRate=player.playbackRate=canvasSettings.current.speed}
      watchKey=n.id;return
    }
    const frame=el(wrap,'div','rt-video'),mov=el(frame,'video','rt-movie');
    watchKey=n.id;player=mov;mov.preload='metadata';mov.playsInline=true;
    if(m.stream)mov.crossOrigin='anonymous';
    if(available(m.poster||n.cover))mov.poster=m.poster||n.cover;
    const controls=el(frame,'div','rt-controls');
    const play=ib(controls,'播放','play',()=>mov.paused?mov.play().catch(()=>say('视频无法播放，请核对文件。')):mov.pause());
    mov.onclick=()=>play.click();
    const seek=el(controls,'input');seek.type='range';seek.min='0';seek.max=String(m.duration||1);
    seek.value='0';seek.step='any';seek.setAttribute('aria-label','播放位置');
    const time=el(controls,'span');
    const mute=ib(controls,'静音','sound',()=>{mov.muted=!mov.muted;mute.replaceChildren();icon(mute,mov.muted?'muted':'sound');mute.setAttribute('aria-pressed',String(mov.muted));mute.title=mov.muted?'取消静音':'静音';mute.setAttribute('aria-label',mute.title)});
    ib(controls,'全屏查看','fit',()=>showPreview(n));
    const spec=el(wrap,'p','rt-tech');
    if(typeof canvasSettings!=='undefined'){
      mov.muted=canvasSettings.current.muted;
      mov.defaultPlaybackRate=mov.playbackRate=canvasSettings.current.speed;
      if(mov.muted){
        mute.replaceChildren();icon(mute,'muted');mute.title='取消静音';mute.setAttribute('aria-label',mute.title);mute.setAttribute('aria-pressed','true')
      }
    }
    if(m.hasAudio===false){mov.muted=true;mute.disabled=true;mute.title='无音轨';mute.setAttribute('aria-label','无音轨');mute.replaceChildren();icon(mute,'muted')}
    function stamp(t){const whole=Math.max(0,Math.floor(t||0));return Math.floor(whole/60)+':'+String(whole%60).padStart(2,'0')}
    function sync(){
      const duration=Number.isFinite(mov.duration)?mov.duration:m.duration;
      time.textContent=stamp(mov.currentTime)+' / '+stamp(duration);seek.value=String(mov.currentTime);specs()
    }
    function playing(){
      const state=mov.paused?'播放':'暂停';
      play.replaceChildren();icon(play,mov.paused?'play':'pause');
      play.setAttribute('aria-label',state);play.title=state
    }
    function specs(){
      const p=[mov.videoWidth?mov.videoWidth+' × '+mov.videoHeight:'',m.vfr?'可变帧率':m.fps?Number(m.fps.toFixed(3))+' fps':'',m.audioLabel||(m.hasAudio===false?'无音轨':m.hasAudio?'含音频':'')].filter(Boolean);
      const shot=m.shots?.find(x=>x.start<=mov.currentTime&&x.end>mov.currentTime);
      if(shot)p.push(shot.chapter+' '+shot.id);
      const text=p.join('   ·   ');
      if(spec.textContent!==text)spec.textContent=text
    }
    seek.oninput=()=>{mov.currentTime=Number(seek.value);sync()};
    mov.onloadedmetadata=()=>{
      if(player!==mov)return;
      seek.max=String(mov.duration||m.duration||1);
      resume(offset);specs();sync();
      if(autoplay)mov.play().catch(()=>{})
    };
    mov.onloadeddata=()=>{
      if(m.poster||player!==mov||!mov.videoWidth||!mov.videoHeight)return;
      // 仅复用已经解码的画面，不为列表里的每张卡片再开一套播放器。
      const thumb=document.createElement('canvas');
      const ratio=Math.min(320/mov.videoWidth,180/mov.videoHeight,1);
      thumb.width=Math.max(1,Math.round(mov.videoWidth*ratio));
      thumb.height=Math.max(1,Math.round(mov.videoHeight*ratio));
      try{
        thumb.getContext('2d').drawImage(mov,0,0,thumb.width,thumb.height);
        m.poster=n.cover=thumb.toDataURL('image/jpeg',.8);
        if(view==='gallery')refreshProduct(n);else paint()
      }catch{/* 不支持跨源取帧时保留格式和时长。 */}
    };
    mov.ontimeupdate=sync;mov.onplay=mov.onpause=playing;mov.onerror=()=>{spec.textContent='视频暂时不可读，可在项目档案核对来源。'};
    mov.src=m.url;sync();specs()
  }
  function showPreview(n){
    if(!n)return;
    if(n.commit)return execute(ctx.git,project,n);
    const m=mediaOf(n)[node===n?medIndex:0];
    if(ctx.compare&&m&&(available(m.url)||m.type==='text')){
      const sec=node===n?player?.currentTime||0:times.get(n.id)||0;
      const candidates=project.versions.flatMap(v=>mediaOf(v).filter(x=>x.type===m.type&&(x.type==='text'||available(x.url))).map(x=>({...x,nodeId:v.id,start:sec})));
      const at=candidates.findIndex(x=>x.nodeId===n.id&&x.id===m.id);
      if(at>=0){player?.pause();return execute(ctx.compare,project,candidates,at,-1,sec)}
    }
    if(!available(m?.url)&&!available(poster(n))&&m?.type!=='text'){
      if(n.files?.length)return execute(ctx.readFile,project,n,n.files[0]);
      return say('这个版本暂无预览，打开项目档案核对原件。')
    }
    if(preview)preview.close();
    const dlg=el(root,'dialog','rt-viewer');preview=dlg;
    dlg.setAttribute('aria-label',title(n)+' · 预览');
    const info=el(dlg,'header');el(info,'strong','rt-nowrap',title(n));ib(info,'关闭预览','close',()=>dlg.close());
    const inner=el(dlg,'div','rt-viewbody');let expanded;
    if(m?.type==='text')el(inner,'pre','rt-fulltext',m.text||'');
    else if(['video','audio'].includes(m?.type)&&available(m.url)){
      const autoplay=player&&!player.paused,sec=node===n?player?.currentTime||0:times.get(n.id)||0;
      player?.pause();
      expanded=el(inner,m.type);expanded.controls=true;expanded.onloadedmetadata=()=>{expanded.currentTime=Math.min(sec,expanded.duration||Infinity);if(autoplay)expanded.play().catch(()=>{})};expanded.src=m.url;
    }else{
      const img=el(inner,'img');img.alt=title(n);img.src=m?.type==='image'?m.url:poster(n);
      img.onclick=()=>img.classList.toggle('rt-actual')
    }
    dlg.onclose=()=>{
      if(expanded){
        const t=expanded.currentTime;expanded.pause();times.set(n.id,t);if(player&&node===n)resume(t);
        expanded.removeAttribute('src');expanded.load()
      }
      dlg.remove();if(preview===dlg)preview=null
    };
    dlg.showModal()
  }
  function setSize(next){
    const width=clamp(next,Math.min(336,root.clientWidth),Math.max(336,root.clientWidth-320));
    if(!Number.isFinite(width))return;
    root.style.setProperty('--rt-panel-size',width+'px');
    drawer?.querySelector('.rt-grip')?.setAttribute('aria-valuenow',String(Math.round(width)))
  }
  function setExpanded(on){
    detailZoomed=on;root.classList.toggle('rt-wide',on);
    const b=drawer?.querySelector('.rt-max');
    if(b){b.title=on?'还原面板':'展开面板';b.setAttribute('aria-label',b.title);b.replaceChildren();icon(b,on?'minimize':'expand')}
  }
  function panelRows(box,n,video){
    const tabs=el(box,'div','rt-tabs'),details=el(box,'div','rt-tabcontent');
    const labels=[video?'交评文件':'文件改动','任务记录','恢复情况'];
    function row(heading,caption,key,fn){
      const b=el(details,fn?'button':'div','rt-row');
      if(fn){b.type='button';b.onclick=fn}
      icon(b,key);
      const t=el(b,'span','rt-filename rt-nowrap',heading);t.title=heading;
      if(caption)el(b,'small','rt-nowrap',caption);
      if(fn)icon(b,'right');return b
    }
    function empty(text){el(details,'p','rt-empty',text)}
    function populate(){
      details.replaceChildren();
      Array.from(tabs.children).forEach((b,i)=>b.setAttribute('aria-pressed',String(i===section)));
      if(section===0){
        if(video){
          mediaOf(n).forEach((m,j)=>{
            const b=row(m.name||m.path?.split('/').at(-1)||m.label||'视频文件',medIndex===j?'正在预览':'','film',()=>changeMedia(j));
            if(medIndex===j)b.classList.add('rt-row-active')
          });
        }else if(n.files?.length){
          for(const f of n.files){
            const hint=({A:'新增',M:'已修改',R:'已更名',D:'已删除',C:'复制'})[f.change]||f.change||f.kind||'';
            const fileRow=row(f.name||String(f.path).split(/[\\/]/).at(-1),f.missing?'缺失':hint,'doc',()=>{
              if(ctx.readFile)return execute(ctx.readFile,project,n,f,fileRow);
              execute(ctx.archive,project)
            });
            fileRow.title=f.path||f.name
          }
          if(n.commit&&n.changes>n.files.length)row('其余 '+(n.changes-n.files.length)+' 个文件','在 Git 历史中查看','history',()=>execute(ctx.git,project,n))
        }else empty('尚未关联具体文件。')
      }else if(section===1){
        if(n.tasks?.length){
          const states={run:'进行中',done:'本轮结束',stop:'已中断',ask:'待确认',error:'出错'};
          const names=routeTreeNames([n.gitPath,...n.tasks.map(t=>t.worktreePath)]);
          const here=t=>!!n.gitPath&&t.worktreePath===n.gitPath;
          const tasks=n.tasks.slice().sort((a,b)=>Number(here(b))-Number(here(a)));
          for(const t of tasks){
            const name=t.title||t.ai||'关联工作';
            const b=row(name,states[t.state]||t.state||t.ai,'bot',ctx.task?()=>execute(ctx.task,project,n,t):null);
            if(t.id)b.dataset.task=t.id;
            const tree=names.get(t.worktreePath);
            const meta=[tree,t.branch,t.ai!==name?t.ai:''].filter(Boolean);
            if(!meta.length)continue;
            const label=b.querySelector('.rt-filename');
            label.replaceChildren();label.classList.add('rt-task-label');
            el(label,'span','rt-nowrap',name);
            el(label,'span','rt-task-meta rt-nowrap',meta.join(' · '));
            const title=[name,here(t)?'当前查看的工作树':'',t.worktreePath,t.branch?'登记分支 '+t.branch:'',t.created?formatTime(t.created):''].filter(Boolean).join('\n');
            b.title=label.title=title;
            if(here(t)&&names.size>1)b.classList.add('rt-task-here')
          }
        }else empty('尚无可核对的任务记录。');
        if(ctx.task)row('查看任务与存档','','history',()=>execute(ctx.task,project,n))
      }else{
        el(details,'p','rt-recovery',n.protection||project.protectedText||'未取得恢复验证结果。');
        row('查看项目档案','','book',()=>execute(ctx.archive,project));
        row('进入备份与恢复','','shield',()=>execute(ctx.protect,project))
      }
    }
    labels.forEach((name,i)=>btn(tabs,name,()=>{section=i;populate()},null,'rt-tab'));
    populate()
  }
  function changeMedia(index){
    if(!node||index===medIndex)return;
    const sec=player?.currentTime||0,started=player&&!player.paused;
    medIndex=index;showDrawer(sec,started)
  }
  function createDrawer(){
    drawer=el(root,'section','rt-drawer');drawer.setAttribute('aria-label','版本详情');
    const grip=el(drawer,'div','rt-grip');
    grip.tabIndex=0;grip.title='拖动调整详情宽度';grip.setAttribute('role','separator');grip.setAttribute('aria-orientation','vertical');grip.setAttribute('aria-label',grip.title);
    grip.onpointerdown=e=>{if(detailZoomed)return;grip.setPointerCapture(e.pointerId);e.preventDefault()};
    grip.onpointermove=e=>{if(grip.hasPointerCapture(e.pointerId))setSize(root.getBoundingClientRect().right-e.clientX)};
    grip.onlostpointercapture=()=>storage('width',drawer?.offsetWidth||0);
    grip.onkeydown=e=>{if(e.key==='ArrowLeft'||e.key==='ArrowRight'){e.preventDefault();setSize(drawer.offsetWidth+(e.key==='ArrowLeft'?16:-16));storage('width',drawer.offsetWidth)}};
    const header=el(drawer,'div','rt-drawerhead');icon(header,'history');el(header,'strong','','版本详情');
    const max=ib(header,'展开面板','expand',()=>setExpanded(!detailZoomed));max.classList.add('rt-max');
    const extra=ib(header,'更多版本操作','more',()=>nodeOptions(extra,node));
    ib(header,'关闭版本详情','close',dismiss);setExpanded(detailZoomed);
  }
  function showDrawer(sec=0,started=false){
    hideMenu();release();
    const n=node,media=mediaOf(n),video=media.some(m=>m.type==='video');
    ctx.touchMedia?.(project,n);
    root.classList.add('rt-selected');
    root.classList.toggle('rt-hasvideo',video);
    if(!drawer)createDrawer();
    else{
      drawer.querySelector('.rt-pane')?.remove();
      drawer.querySelector('.rt-footbar')?.remove()
    }
    const box=el(drawer,'div','rt-pane');
    const row=el(box,'div','rt-title');
    const heading=el(row,'h2','',title(n));heading.title=title(n);
    const flag=n.flag||(n.id===project.current?project.status:'');
    if(flag){const f=el(row,'span','rt-tag'+(pauseFlag(flag)?' rt-wait':''));if(pauseFlag(flag))icon(f,'pause');el(f,'span','',flag)}
    if(n.branch||n.version){
      const meta=el(box,'div','rt-meta');
      if(n.branch){icon(meta,'branch');const b=refLabel.set(el(meta,'span','rt-nowrap'),n.branch);b.title=n.branch}
      if(n.version){
        if(n.branch)el(meta,'span','','·');
        const value=el(meta,'span','rt-rev',String(n.version).length>=30?n.version.slice(0,8):n.version);
        value.title=n.version;
        ib(meta,'复制版本号','copy',async()=>{
          try{await navigator.clipboard.writeText(String(n.version));say('已复制版本号。')}
          catch{const s=window.getSelection();s.selectAllChildren(value);say('已选中版本号，按 Ctrl+C 复制。')}
        })
      }
    }
    if(media.length>1){
      const selector=el(box,'div','rt-modes rt-variants');
      media.forEach((m,j)=>{
        const b=btn(selector,m.label||'版本 '+(j+1),()=>changeMedia(j));b.setAttribute('aria-pressed',String(medIndex===j))
      })
    }
    if(media.length||poster(n))mediaDetails(box,n,media[medIndex],sec,started);
    if(n.deferred&&ctx.loadMedia){
      const current=drawer;
      el(box,'p','rt-summary','正在载入原件预览…');
      ctx.loadMedia(project,n).then(()=>{
        if(view==='gallery')refreshProduct(n);else if(root?.isConnected)paint();
        if(node!==n||current!==drawer||!box.isConnected)return;
        const top=box.scrollTop;
        showDrawer();drawer.querySelector('.rt-pane').scrollTop=top;
      }).catch(()=>say('暂时无法读取文件，请核对原位置。'))
    }else if(n.unavailable)el(box,'p','rt-summary',n.markIssue||(n.liveText?'文稿可能已变化或暂时无法预览。可重新读取磁盘上的当前内容。':'未能读取此文件，或内容不适合公开预览。'));
    if(n.liveText&&!n.deferred&&ctx.readFile){
      btn(box,'读取当前文稿',()=>execute(ctx.readFile,project,n,n.files[0]),'doc','rt-outline rt-current-text')
    }
    if(n.summary)el(box,'p','rt-summary',n.summary);
    if(n.ai||n.time){
      const by=el(box,'div','rt-author');
      if(n.ai){icon(by,'bot');el(by,'span','',n.ai)}
      if(n.ai&&n.time)el(by,'span','','·');
      if(n.time)el(by,'span','',formatTime(n.time))
    }
    panelRows(box,n,video);
    const status=el(box,'div','rt-protect');
    const protection=n.protection||project.protectedText||'尚无独立备份记录';
    const warn=/未|部分|缺|异常|风险|待|无/.test(protection);
    status.classList.toggle('rt-risk',warn);icon(status,warn?'alert':'shield');
    el(status,'span','',protection);
    const foot=el(drawer,'div','rt-footbar');
    const plan=ctx.compare&&routePairPlan(project,n,null,medIndex);
    const canCompare=plan&&media.length;
    const compareButton=cls=>{
      const label=plan.target===n?'双版对比':n.byFileTime?'对比前一份':'对比上一版';
      const button=btn(foot,label,()=>compare(n),plan.target===n?'compare':'swap',cls);
      if(plan.target!==n)button.title=(n.byFileTime?'按文件时间，与':'与')+'「'+title(plan.target)+'」对比。也可按住 Ctrl 点选另一份。'
    };
    if(n.commit){
      btn(foot,'任务与存档',()=>execute(ctx.task,project,n),'history','rt-outline');
      btn(foot,'定位 Git 历史',()=>execute(ctx.git,project,n),'branch','rt-accent');
    }else if(video){
      btn(foot,'查看工程',()=>execute(ctx.reveal,project,n),'open','rt-outline');
      if(canCompare)compareButton('rt-accent');
      else btn(foot,'播放预览',()=>showPreview(n),'play','rt-accent')
    }else{
      if(canCompare)compareButton('rt-outline');
      else btn(foot,'项目档案',()=>execute(ctx.archive,project),'book','rt-outline');
      const copy=!!ctx.openCopy&&(n.copy??!!n.version);
      btn(foot,copy?'在新目录打开':'查看原件',()=>execute(copy?ctx.openCopy:ctx.reveal,project,n),'open','rt-accent');
    }
  }
  function dismiss(){
    pairing=null;
    hideMenu();release();node=null;detailZoomed=false;medIndex=0;section=0;
    drawer?.remove();drawer=null;root.classList.remove('rt-selected','rt-hasvideo','rt-wide');
    if(view==='gallery'){
      gallery();
      if(galleryOrigin&&galleryOrigin.query===search){
        const origin=products.get(galleryOrigin.id);
        if(origin&&galleryPage.clientWidth!==galleryOrigin.width)galleryPage.scrollTop=Math.max(0,origin.offsetTop-galleryOrigin.y);
        else galleryPage.scrollTop=galleryOrigin.top
      }
      galleryOrigin=null
    }
    else{
      if(beforeDrawer){
        autoFit=beforeDrawer.autoFit;
        if(!autoFit)restorePosition=beforeDrawer;
      }
      measure(true)
    }
    beforeDrawer=null
  }
  function pick(n,peer=false){
    if(peer&&node&&node!==n)return compare(node,n);
    if(node===n&&!detailZoomed)return;
    if(!node&&view==='route'&&layout)beforeDrawer=autoFit?{autoFit}:{...camera(n.id),autoFit:false};
    if(!node&&view==='gallery'&&galleryPage){
      const b=products.get(n.id);
      galleryOrigin={id:n.id,query:search,top:galleryPage.scrollTop,width:galleryPage.clientWidth,y:(b?.offsetTop||0)-galleryPage.scrollTop}
    }
    pairing=null;node=n;section=0;medIndex=0;
    showDrawer(times.get(n.id)||0);
    if(view==='gallery')gallery({reveal:true});
    else if(layout)measure(true)
  }
  function mode(name,initial=false){
    pairing=null;hideMenu();if(!initial)capturePosition();view=name;updateResults(results[hit]?.id);
    if(name==='route'&&routePosition)restorePosition=routePosition;
    for(const b of modes?.children||[])b.setAttribute('aria-pressed',String(b.dataset.view===name));
    if(name==='route')graph();else gallery({reveal:!!node})
  }
  function begin(p,versionId,initial='route',backState=null){
    close();
    project=p;view='route';node=null;section=0;medIndex=0;detailZoomed=false;search='';hit=-1;openedMatch=false;results=[];matching.clear();
    autoFit=true;drag=null;layout=null;restorePosition=null;preview=null;routePosition=null;galleryTop=0;beforeDrawer=null;galleryOrigin=null;
    abort=new AbortController();const signal=abort.signal;
    root=el(host,'div','rt-root');
    if(storage('width'))setSize(Number(storage('width')));
    const canvas=el(root,'div','rt-work');
    let titleMenu;modes=null;
    if(!ctx.sharedHead){
    const toolbar=el(canvas,'div','rt-head');
    const head=el(toolbar,'div','rt-project');
    titleMenu=btn(head,project.name,null,null,'rt-name');
    icon(titleMenu,'chevron');
    titleMenu.title=project.name;
    titleMenu.onclick=()=>options(titleMenu,[
      ['返回项目库',ctx.back,'back'],
      ['项目档案',ctx.archive?()=>execute(ctx.archive,project):null,'book'],
      ['备份与恢复',ctx.protect?()=>execute(ctx.protect,project):null,'shield'],
      ['任务记录',ctx.task?()=>execute(ctx.task,project,node):null,'history'],
      ['生成交接摘要',ctx.handoff?()=>execute(ctx.handoff,project):null,'doc'],
      ['整理项目信息',ctx.edit?()=>execute(ctx.edit,project):null,'open']
    ]);
    modes=el(toolbar,'div','rt-modes');
    btn(modes,'发展路线',()=>mode('route')).dataset.view='route';
    btn(modes,'成果版本',()=>mode('gallery')).dataset.view='gallery';
    const git=btn(modes,'Git 历史',()=>{if(project.git)execute(ctx.git,project);else{
      say('此项目没有可读取的 Git 历史，已打开原始档案。');execute(ctx.archive,project)
    }});git.dataset.view='git';
    ib(toolbar,'搜索版本（Ctrl+F）','search',focusSearch);
    }
    findBar=el(canvas,'div','rt-find');findBar.hidden=true;
    findInput=el(findBar,'input');findInput.type='search';findInput.placeholder='版本、文件、工具…';findInput.setAttribute('aria-label','搜索版本、文件或工具');
    findInput.value='';findInput.title='回车打开，继续回车查看下一条，Shift+回车查看上一条';
    findCount=el(findBar,'small');findCount.setAttribute('role','status');
    prevHit=ib(findBar,'上一个匹配','right',()=>seek(-1));
    nextHit=ib(findBar,'下一个匹配','right',()=>seek(1));
    ib(findBar,'结束搜索','close',cancelSearch);
    findInput.oninput=e=>{if(!e?.isComposing)changeSearch()};
    findInput.addEventListener?.('compositionend',changeSearch,{signal});
    findInput.onkeydown=e=>{
      if(e.key==='Enter'&&!e.isComposing&&e.keyCode!==229){
        e.preventDefault();seek(e.shiftKey?-1:openedMatch&&node===results[hit]?1:0)
      }
    };
    sheet=el(canvas,'div','rt-sheet');
    if(!Array.isArray(project.versions)||!project.versions.length){
      if(titleMenu)titleMenu.onclick=()=>execute(ctx.back);
      modes?.replaceChildren();findBar.remove();findBar=null;
      el(sheet,'p','rt-empty','暂无可核对的版本线索。');
      btn(sheet,'查看项目档案',()=>execute(ctx.archive,project),'open','rt-outline');
      return
    }
    const key=p.routeKey||p.id;
    let saved=backState?.project===key?backState:sessions.get(key);
    if(versionId&&saved?.node!==versionId)saved=null;
    const start=project.versions.find(n=>n.id===(versionId||saved?.node));
    if(saved?.node&&!start)saved=null;
    if(saved){
      findInput.value=saved.query;
      findBar.hidden=!saved.find;
      view=initial==='gallery'?'gallery':'route';
      openedMatch=!!saved.openedMatch;
      updateResults(saved.match);
      galleryTop=saved.galleryTop;
      galleryOrigin=saved.galleryOrigin||null;
      routePosition=saved.routePosition;
      beforeDrawer=saved.beforeDrawer||null;
      if(start){
        node=start;section=saved.section;detailZoomed=saved.detailZoomed;
        const idx=start.media?.findIndex(m=>m.id===saved.media&&m.fingerprint===saved.fingerprint)??-1;
        medIndex=Math.max(0,idx);
        showDrawer(idx>=0?saved.time:0);
        drawer.querySelector('.rt-pane').scrollTop=saved.drawerTop;
      }
    }else if(!start&&!versionId&&initial!=='gallery'){
      try{const s=JSON.parse(storage('position.'+project.id));if([s.x,s.y,s.k].every(Number.isFinite)&&s.k>=.12&&s.k<=2.5)restorePosition=s}catch{}
    }
    mode(initial==='gallery'?'gallery':'route',true);if(start&&!saved)pick(start);
    window.addEventListener('blur',()=>{if(typeof canvasSettings!=='undefined'&&canvasSettings.current.blur)player?.pause()},{signal});
    window.addEventListener('pointerdown',e=>{if(menu&&!menu.contains(e.target)&&!menuOwner?.contains(e.target))hideMenu()},{capture:true,signal});
    window.addEventListener('keydown',e=>{
      if(!visible()||document.querySelector('dialog[open]')||e.isComposing||e.keyCode===229)return;
      if(e.key==='Escape'){
        if(menu)hideMenu();else if(!findBar.hidden)cancelSearch();else if(node)dismiss();else execute(ctx.back);
        e.preventDefault();e.stopImmediatePropagation();return
      }
      if(e.ctrlKey&&!e.altKey&&e.key.toLowerCase()==='f'){e.preventDefault();e.stopImmediatePropagation();focusSearch();return}
      if(e.defaultPrevented||menu||e.altKey||e.ctrlKey||e.metaKey||e.target.isContentEditable)return;
      if(view==='gallery'&&galleryKey(e))return;
      if(view==='route'&&layout&&!detailZoomed&&!e.shiftKey&&/^Arrow(Left|Right|Up|Down)$/.test(e.key)){
        const spot=e.target.closest?.('.rt-spot');
        if(!spot&&e.target!==stage&&e.target!==document.body)return;
        const here=layout.byId.get(spot?.dataset.id||node?.id);
        const next=here?(cursor??=createGraphCursor())(layout.items,here,e.key):layout.current;
        e.preventDefault();e.stopImmediatePropagation();
        if(next){
          pick(next.n);
          if(overview()){autoFit=false;k=1;center(layout.byId.get(next.id),true)}
          stage.focus({preventScroll:true})
        }
        return
      }
      if(e.target.matches('input,textarea,button,select,video,audio'))return;
      if(e.key==='+'||e.key==='-'||e.key==='Home'){
        if(view==='route'){e.preventDefault();e.stopImmediatePropagation();if(e.key==='Home')fit();else zoom(k*(e.key==='+'?1.16:.86))}
      }
    },{capture:true,signal})
  }
  function close(){
    pairing=cursor=null;
    const state=snapshot();
    if(state){
      sessions.delete(state.project);sessions.set(state.project,state);
      if(sessions.size>32)sessions.delete(sessions.keys().next().value)
    }
    if(project&&layout&&view==='route'&&!node)storage('position.'+project.id,autoFit?'':JSON.stringify({x,y,k}));
    hideMenu();preview?.close();release();abort?.abort();resize?.disconnect();cancelAnimationFrame(renderId);
    renderId=0;phase=0;cards.clear();times.clear();matching.clear();results=[];drawer=stage=node=null;root?.remove();root=null;project=null;
    summaryGroups=summaryNode=summaryLayer=layout=layer=nodes=lines=map=null;drag=null;clearGallery()
  }
  function previewChanged(n){
    if(view==='gallery')refreshProduct(n);
    else if(layout?.byId.get(n.id)?.n===n)paint()
  }
  return {open:begin,close,focusSearch,resume,snapshot,previewChanged,selection:()=>node?.id||'',changeView:name=>{if(project?.versions.length&&view!==name)mode(name)},redraw:()=>{if(visible()&&map&&view==='route'){map._geometry=null;minimap()}}}
}
