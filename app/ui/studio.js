'use strict';
const isDocumentPath=path=>/\.(md|txt|rs|js|css|csv|toml|json|srt|ass|vtt)$/i.test(path);
function textExcerpt(buffer){
  const bytes=new Uint8Array(buffer),truncated=bytes.byteLength>131072;
  const text=new TextDecoder('utf-8',{fatal:true}).decode(bytes.subarray(0,131072),{stream:truncated});
  return {text,truncated}
}
// 仅计算待预读的原始文件字节，媒体解码和 DOM 开销另计。
function previewBudget(){
  let remaining=8*1024**2,slots=32;
  return f=>{
    if(f&&!f.missing&&Number.isSafeInteger(f.size)&&f.size>32*1024**2&&/\.mp4$/i.test(f.path))return 'later';
    if(!f||f.missing||!Number.isSafeInteger(f.size)||f.size<0||f.size>32*1024**2||
      !/\.(png|jpe?g|webp|gif|md|txt|rs|js|css|csv|toml|json|srt|ass|vtt|mp4|webm|mp3|wav|ogg)$/i.test(f.path))return 'none';
    if(f.size>2*1024**2||f.size>remaining||!slots)return 'later';
    remaining-=f.size;slots--;return 'now'
  }
}
function previewStore(evict,maxBytes=80*1024**2,maxItems=96){
  const entries=new Map();let bytes=0;
  function drop(key){
    const row=entries.get(key);
    if(row){entries.delete(key);bytes-=row.size;evict(row.item)}
  }
  return {
    drop,
    get(key){
      const row=entries.get(key);
      if(row){entries.delete(key);entries.set(key,row);return row.item}
    },
    put(key,item,size){
      drop(key);
      while(entries.size&&(entries.size>=maxItems||bytes+size>maxBytes))drop(entries.keys().next().value);
      entries.set(key,{item,size});bytes+=size
    },
    clear(){for(const key of entries.keys())drop(key)}
  }
}
// 同一次盘点的项目对象共享未完成的读取，重新盘点得到的对象不会沿用旧请求。
function shareProjectRead(read){
  const active=new WeakMap();
  return project=>{
    if(!active.has(project))active.set(project,read(project).finally(()=>active.delete(project)));
    return active.get(project)
  }
}
// 试用库中的图集用于演示设计，所有任务、存档、扫描和批注仍从本机取回。
function createStudio(ctx){
  const {page,header,content,nav,ico,btn,ib,label,box,line,dialog,modal,bottom,host,cmp}=ctx;
  const prefs=typeof canvasSettings==='undefined'?null:canvasSettings;
  const ask=(action,args={})=>call('studio',{request:{action,...args}});
  const lib=(action,args={})=>call('library',{request:{action,...args}});
  const store=(id,extra)=>ask('preferences',{project:id,...extra});
  const now=()=>Math.floor(Date.now()/1000);
  const flash=h('div','ws-flash',null,page);flash.hidden=true;flash.setAttribute('role','status');
  let timeout,noticeFrom;
  function note(msg,from=''){
    clearTimeout(timeout);noticeFrom=from;
    flash.textContent=String(msg);flash.hidden=false;timeout=setTimeout(()=>flash.hidden=true,5800)
  }
  const act=fn=>async(...args)=>{try{return await fn(...args)}catch(e){note(e)}};
  const cache=new Map();
  const mediaCache=previewStore(({project,id,media})=>{
    if(media.url?.startsWith('blob:'))URL.revokeObjectURL(media.url);
    if(media.token)call('release_stream',{token:media.token}).catch(()=>{});
    const p=all.find(p=>p.id===project);if(!p)return;
    const n=p.versions.find(n=>n.id===id);
    if(!n?.media?.some(m=>m.id===media.id&&m.fingerprint===media.fingerprint))return;
    n.media=n.media.filter(m=>m.id!==media.id);n.deferred=true;
    if(n.cover&&(n.cover===media.url||n.cover===media.poster))n.cover='';
    if(p.cover&&(p.cover===media.url||p.cover===media.poster))p.cover='';
    routes.previewChanged?.(n)
  });
  const url=blob=>URL.createObjectURL(blob);
  function bytes(project,file,limit){
    return call('preview_bytes',{project,file,limit}).then(b=>b instanceof ArrayBuffer?b:new Uint8Array(b).buffer)
  }
  function smallArt(file,rects){
    return bytes('art',file).then(async bytes=>{
      // 设计稿图集在客户端按卡片显示，不写回原图，也不冒充原工程截图。
      const art=await createImageBitmap(new Blob([bytes],{type:'image/png'}));
      for(const [key,[x,y,w,h]] of Object.entries(rects)){
        const c=document.createElement('canvas');c.width=w;c.height=h;
        c.getContext('2d').drawImage(art,x,y,w,h,0,0,w,h);
        cache.set(key,url(await new Promise(ok=>c.toBlob(ok))));
      }
      art.close()
    })
  }
  const atlas=ctx.places?Promise.resolve():Promise.allSettled([
    smallArt('项目.png',{app:[721,258,394,241],hall:[1157,256,394,244],portrait:[293,625,390,234],pixel:[725,625,390,233],foyer:[1158,625,393,232]}),
    smallArt('路线.png',{glass:[840,246,193,118],paper:[841,684,193,115],plain:[537,601,161,93]}),
    smallArt('详情.png',{count:[1050,257,471,236]})
  ]);
  const typeMap=[
    ['工作盘/岛屿来信','film','双版演示','已暂停'],['工作盘/松林手记','app','检索试作','进行中'],
    ['工作盘/南岸展厅','hall','结构与材质方案','待确认'],['旧档盘/风铃少女','portrait','模型依赖待核对','待确认'],
    ['试验项目/星屿便签','pixel','像素风 · 便签计数','进行中'],['工作盘/北区/方案','foyer','北区设计方案','待确认']
  ];
  function describe(p){
    const at=ctx.places?-1:typeMap.findIndex(([dir])=>p.locations.includes(dir)),spec=typeMap[at];
    const theme=spec?.[1]||'',branch=p.id==='canvas'?'主线':p.kind;
    return {...p,demo:!ctx.places,theme,order:at<0?99:at,
      cover:cache.get(theme)||'',subtitle:spec?.[2]||p.locations[0],branch,
      status:p.missing?'位置离线':p.hasMissingRefs?'待核对':spec?.[3]||'已收录',
      protectedText:p.hasMissingRefs?'工程依赖待核对':'暂未验证独立副本',versions:[],current:''}
  }
  let graph, state, all=[], dotData, screen='', selected, listMode=false, filter='全部项目',kind='',phase='',author='',order='默认',query='',cols=3,dragId;
  let layout={parent:new Map(),children:new Map(),eligible:new Map()};
  const choices=p=>state?.choices?.[p.id]||{};
  function marks(id){return ask('reviewMarks',{project:id})}
  function setChoice(p,update){
    const old=choices(p),v={...old,...update};state.choices[p.id]=v;
    return store(p.id,v).then(result=>{if(ctx.places&&['archived','experiment','favorite','pin'].some(key=>Object.hasOwn(update,key)))regroup();return result}).catch(e=>{state.choices[p.id]=old;throw e})
  }
  function syncChoices(p){
    const pref=choices(p),focused=p.versions.find(n=>n.id===pref.current);
    if(focused)p.current=focused.id;
    const cover=p.versions.find(n=>n.id===pref.cover)?.cover;
    if(cover)p.cover=cover;
    return p
  }
  function protectStatus(p,b){
    const v=b.projects.find(i=>i.id===p.id);
    if(v?.count)p.protectedText=({damaged:'副本有异常',partial:'部分保护，仍有缺件',restored:'已恢复至新目录，仅核对文件',verified:'本机副本已校验，仍为同盘',stored:'有本机副本，未单独校验'})[v.state]||'保护范围待核对';
    else if(p.theme==='film')p.protectedText='工程和素材尚未备份';
  }
  async function hydrate(data){
    if(ctx.places)pendingRevision=await readRevision();
    const root=await ask('studioOverview');state=root;
    const git=await ask('seedGraph').catch(()=>null);graph=git;
    const entries=data.projects.filter(p=>!p.ignored).map(describe);
    if(ctx.places){
      const labels=projectLabels(entries);
      for(const p of entries){
        const [alias,...parts]=p.locations[0].split('/');
        p.subtitle=[data.paths?.[alias]||alias,...parts].join('\\');
        p.name=labels.get(p.id)||p.name
      }
    }
    if(git?.commits?.length){
      const newest=git.commits.reduce((max,c)=>Math.max(max,Date.parse(c.d)||0),0);
      entries.push(describe({id:'canvas',name:'星屿便签',kind:'软件',git:true,locations:['试验项目/星屿便签'],count:git.commits.length,level:'A',modified:Math.floor(newest/1000)}))
    }
    await atlas;
    all=entries.map(p=>({...p,cover:cache.get(p.theme)||p.cover}));
    const b=await call('protect',{request:{action:'protection'}});
    const film=all.find(p=>p.id===root.film);
    if(ctx.places)regroup(data);
    if(film){
      const f='工作盘/岛屿来信/放映/灯塔.png';
      if(!cache.has('film'))try{cache.set('film',url(new Blob([await bytes(film.id,f)],{type:'image/png'})))}catch{}
      film.cover=cache.get('film')||'';
    }
    for(const p of all){
      protectStatus(p,b);
      if(p.id==='canvas')notesGraph(p);
      if(choices(p).cover&&p.id!=='canvas')await fill(p);
    }
    dotData=await queueData(data,b);lastUpdate=Date.now();
  }
  function mergeInfo(d,b,arr){
    // 项目归属只取本次读取的完整路径。工作树显示名可能同名，也可能带本地身份后缀。
    const owners=new Map(),trees=new Map();
    if(ctx.places)for(const row of d.projects){
      const project=which(row.id);
      if(!project||row.ignored)continue;
      trees.set(project.id,row.gitPaths||[]);
      for(const path of trees.get(project.id))owners.set(path,owners.has(path)?null:project.id)
    }
    const taken=k=>arr.flatMap(({p,res})=>{
      const project=ctx.places?owners.get(p):'canvas';
      if(!project)return [];
      return (res[k]||[]).map(x=>({...x,worktree:x.worktree||res.worktree||p.split('\\').at(-1),worktreePath:p,project}))
    });
    const seen=new Set(),unique=xs=>xs.filter(x=>!seen.has(x.id)&&seen.add(x.id));
    return {projects:all,organization:{folders:layout.parent.size,repositories:layout.children.size},waiting:taken('waiting'),uncertain:taken('uncertain'),log:d.log,suggestions:d.suggestions,suggestionsTruncated:d.suggestionsTruncated,notes:d.notes,events:taken('events'),alerts:taken('alerts'),tasks:taken('tasks'),
      decisions:unique(taken('decisions')),backups:b.projects.map(v=>({...v,project:v.id})),backupHistory:b.history,failures:b.failures,
      settings:state.settings,checked:state.checked,trees};
  }
  async function queueData(data,b,arr=null,unavailable=0,details=false){
    if(!arr){
      const refs=await call('activity',{request:{action:'projects'}});
      unavailable=refs.unavailable||0;
      arr=[];
      if(refs.paths.length){
        for(let i=0;i<refs.paths.length;i+=128){
          const paths=refs.paths.slice(i,i+128);
          const checks=await call('activity',{request:{action:'batch',paths,queue:true}});
          for(const [j,row] of (checks.items||[]).entries()){
            if(row.error){unavailable++;continue}
            // 摘要最多带八项。多出来的只按需展开，避免徽标比实际待办少。
            const res=row.alertCount>row.alerts?.length
              ?await call('activity',{request:{action:'status',path:paths[j]}})
              :row;
            arr.push({p:paths[j],res})
          }
        }
      }
    }
    const combined=mergeInfo(data,b,arr);
    combined.unavailable=unavailable;
    combined.log=(combined.log||[]).filter(row=>!/^(工具批注意见|新增画面标记|更新画面标记) · /.test(row.summary));
    combined.marks=details?(await Promise.all(all.filter(p=>state.markCounts[p.id]).map(async p=>
      (await marks(p.id)).map(m=>({...m,project:p.id}))))).flat():[];
    return combined
  }
  let lastUpdate=0,pendingButton,badgeRequest=0;
  function setCount(){
    if(!pendingButton||!dotData)return;
    if(ctx.places)for(const p of all)p.gitPaths=dotData.trees.get(p.id)||[];
    const count=managerPending(dotData).length;
    const badge=pendingButton.querySelector?.('small');
    if(!count){badge?.remove();return}
    if(badge)badge.textContent=String(count);else h('small','',count,pendingButton)
  }
  let pendingRevision=null,checkingRevision=false;
  const readRevision=()=>call('activity',{request:{action:'pendingRevision'}});
  async function checkPending(){
    if(!ctx.places||checkingRevision||!state||page.hidden||!cmp.hidden||document.querySelector('dialog[open]'))return;
    checkingRevision=true;
    try{
      const value=await readRevision();
      if(value!==pendingRevision&&await updateBadge(true))pendingRevision=value
    }catch{/* 暂时没有结果时保留上一次的显示。 */}
    finally{checkingRevision=false}
  }
  async function updateBadge(quiet=false){
    if(!state||page.hidden)return;
    const current=state,request=++badgeRequest;
    try{
      const [data,protection]=await Promise.all([lib('library'),call('protect',{request:{action:'protection'}})]);
      if(current!==state||request!==badgeRequest)return;
      const updated=await queueData(data,protection);
      if(current!==state||request!==badgeRequest)return;
      if(quiet&&document.querySelector('dialog[open]'))return;
      dotData=updated;lastUpdate=Date.now();setCount();
      if(screen==='pending')manager.syncPending?.(updated);
      return true
    }catch{if(!quiet&&current===state&&request===badgeRequest)note('待确认数量暂时无法更新，请在管理中心重新检查。')}
  }
  const mediaFor=(n,cover,key)=>cover?[{id:key||n.id,nodeId:n.id,type:'image',label:n.title,poster:cover,url:cover,fingerprint:'demo-'+n.id}]:[];
  function notesGraph(p){
    const commits=graph.commits,byId=new Map(commits.map(c=>[c.h,c]));
    const paths=new Map(),lane=new Map();
    for(const [name,h] of Object.entries(graph.branches).sort(([a],[b])=>rank(a)-rank(b))){
      let cur=byId.get(h);while(cur&&!paths.has(cur.h)){paths.set(cur.h,name);lane.set(cur.h,axis(name));cur=byId.get(cur.p[0])}
    }
    function rank(k){return k==='main'?0:k.endsWith('像素风')?1:2}
    function axis(k){return k==='main'||k.endsWith('像素风')?0:k.endsWith('深色玻璃')?-1:k.endsWith('复古纸张')?1:2+Object.keys(graph.branches).indexOf(k)}
    const distance=c=>{let i=0;while(c?.p[0]&&i<commits.length){i++;c=byId.get(c.p[0])}return i};
    const formats={'建立独立便签练习项目':['初版','plain'],'补上出行提醒':['提醒','plain'],'增加关键词搜索':['搜索','plain'],'稳定界面':['主线','plain'],'深色玻璃':['深色玻璃','glass'],'复古纸张':['复古纸张','paper'],'像素风':['像素风','pixel'],'增加置顶':['增加置顶','pixel'],'增加便签计数':['便签计数','count']};
    const versions=commits.slice().sort((a,b)=>distance(a)-distance(b)).map(c=>{
      const [label,key]=formats[c.s]||[c.s,''],cover=cache.get(key)||'';
      const n={id:c.h,title:c.s,label,parent:c.p[0]||'',branch:paths.get(c.h)||'其他',lane:lane.get(c.h)??1,version:c.h,
        time:Math.floor(Date.parse(c.d)/1000),ai:({codex:'Codex',claude:'Claude Code',dot:'Dot'})[c.ai[0]]||c.ai[0]||'未署名',
        milestone:c.s==='稳定界面',flag:c.s==='稳定界面'?'稳定版':key==='paper'?'已搁置':'',
        cover,files:c.f.map(([change,path])=>({path,name:path,change,kind:'文本'})),tasks:[],
        summary:(key==='count'?'搜索时显示匹配数和便签总数。':'')+(cover?'演示封面，文件改动来自练习仓。':'已从本地 Git 读取。')};
      n.media=mediaFor(n,cover);return n
    });
    p.versions=versions;p.current=graph.branches['试-Codex-像素风']||graph.head_sha;
    syncChoices(p);
    const end=p.versions.find(n=>n.id===p.current);
    if(end){if(!end.flag)end.flag='当前方向';p.subtitle=(end.branch.split('-').at(-1)||'')+' · '+end.label;p.cover=p.versions.find(n=>n.id===choices(p).cover)?.cover||end.cover||p.cover}
  }
  const formatOf=f=>({__proto__:null,mp4:'video/mp4',webm:'video/webm',mp3:'audio/mpeg',wav:'audio/wav',ogg:'audio/ogg',jpg:'image/jpeg',jpeg:'image/jpeg',png:'image/png',webp:'image/webp',gif:'image/gif'})[f.split('.').at(-1).toLowerCase()];
  const previewKey=(p,f,fp)=>JSON.stringify([p.id,f.path,f.size,fp||f.modified]);
  function touchMedia(p,n){
    if(!n.commit&&n.files?.length&&n.media?.length)mediaCache.get(previewKey(p,n.files[0]))
  }
  async function preview(p,f,nodeId,fp,check){
    const path=f.path,fmt=formatOf(path),key=previewKey(p,f,fp);
    const media={id:path,nodeId,label:f.name,type:fmt?.split('/')[0]||'text',source:path};
    // 定位批注需要本次读取的摘要。相同路径、字节数和修改时间都不能代替原件核对。
    if(check)mediaCache.drop(key);
    if(f.missing)return null;
    // 文稿计入驻留上限，但用户要求重新读取时仍从磁盘核对。
    const cached=(!ctx.places||fmt)&&mediaCache.get(key);
    if(cached)return {...cached.media,nodeId};
    if(f.size>32*1024*1024){
      if(!ctx.places||fmt!=='video/mp4')return null;
      try{
        const {token,fingerprint,timing}=await call('open_stream',{project:p.id,file:path});
        if(!/^[a-f0-9-]{36}$/.test(token))return null;
        if(check&&check.expected!==fingerprint){
          check.changed=true;
          await call('release_stream',{token}).catch(()=>{});
          return null
        }
        Object.assign(media,timing||{},{stream:true,token,fingerprint,url:'http://canvas-stream.localhost/'+token});
        mediaCache.put(key,{project:p.id,id:nodeId,media},10*1024**2);
        return media
      }catch{return null}
    }
    if(!fmt&&!isDocumentPath(path))return null;
    try{
      const b=await bytes(p.id,path,Number.isSafeInteger(f.size)?f.size:undefined),arr=new Uint8Array(b);
      if(check&&Number.isSafeInteger(f.size)&&arr.byteLength!==f.size){check.changed=true;return null}
      if(ctx.places&&!fmt&&Number.isSafeInteger(f.size)&&arr.byteLength!==f.size)return null;
      if(fmt&&arr.length<96)return null;
      const sum=Array.from(new Uint8Array(await crypto.subtle.digest('SHA-256',b)),x=>x.toString(16).padStart(2,'0')).join('');
      if(check&&check.expected!==sum){check.changed=true;return null}
      if(fp&&fp!==sum)throw Error('预览内容有变化');
      media.fingerprint=sum;
      if(ctx.places&&fmt==='video/mp4'){
        try{Object.assign(media,await ask('mediaTiming',{project:p.id,file:path,fingerprint:sum}))}
        catch{/* 未核实帧表时保留秒级定位，播放器独立判断能否解码。 */}
      }
      if(fmt){media.url=url(new Blob([b],{type:fmt}));if(media.type==='image')media.poster=media.url}
      else Object.assign(media,textExcerpt(b));
      mediaCache.put(key,{project:p.id,id:nodeId,media},fmt?arr.byteLength:Math.max(1,media.text.length*2));
      return media;
    }catch{return null}
  }
  async function loadMedia(p,n,check){
    if(!n?.files?.length)return null;
    if(n.reading)return n.reading;
    const reading=preview(p,n.files[0],n.id,null,check);
    if(check){n.media=[];n.cover='';n.deferred=true;n.unavailable=false}
    n.reading=reading.then(media=>{
      n.deferred=false;
      n.markIssue=check?.changed?'原件已变化，未将旧批注套用到当前文件。':'';
      if(media){n.unavailable=false;n.media=[media];if(media.poster)n.cover=media.poster}
      else if(n.cover){n.media=mediaFor(n,n.cover);n.summary+=' 封面为演示图。'}
      else n.unavailable=true;
      return media
    }).finally(()=>{n.reading=null});
    return n.reading
  }
  const fill=shareProjectRead(async p=>{
    if(p.loaded||p.id==='canvas')return p;
    const d=await lib('detail',{project:p.id}),files=d.history.slice().reverse();
    if(!files.length){p.versions=[];return p}
    const node=(file,id,parent,extra={})=>({id,parent,label:file.name,title:file.name,summary:file.evidence,time:file.modified,
      lane:0,branch:'历史线索',version:file.version||'',ai:'未署名',files:[file],tasks:[],protection:p.protectedText,media:[],copy:!file.missing,...extra});
    let versions=[];
    if(p.theme==='film'){
      const details=await ask('studioProject',{project:p.id}),clips=[];
      const meta=details.media.filter(f=>f.path.endsWith('.mp4')).sort((a,b)=>Number(b.path.endsWith('/全字幕.mp4'))-Number(a.path.endsWith('/全字幕.mp4')));
      for(const m of meta){
        const file=files.find(f=>f.path===m.path);
        if(!file)continue;
        const v=await preview(p,file,'screening',m.fingerprint);
        if(!v)continue;
        clips.push({...v,...m,label:m.path.endsWith('/全字幕.mp4')?'全字幕版':'无字幕版',poster:p.cover,hasAudio:true,
          shots:['纸飞机起飞','越过海峡','灯塔亮起','抵达码头'].map((title,i)=>({title,id:'S0'+(i+1),shot:'S0'+(i+1),chapter:'第'+'一二三四'[i]+'章',time:i*4,start:i*4,end:i*4+4}))});
      }
      const pick=pattern=>files.find(f=>pattern.test(f.path))||files[0];
      const intro=pick(/开场_v1/),script=pick(/开场_v2/),plate=pick(/灯塔.png/),edit=pick(/\.drp$/);
      versions=[
        node(intro,'draft','',{label:'初稿',title:'开场初稿'}),
        node(script,'story','draft',{label:'复审稿',title:'开场复审稿',flag:'分镜',milestone:true}),
        node(plate,'wide','story',{label:'灯塔远景',title:'灯塔远景',lane:-1,cover:p.cover,flag:'试验'}),
        node(pick(/试读/),'sound','story',{label:'声音试验',title:'声音试验',lane:1,flag:'保留'}),
        node(edit,'cut','story',{label:'剪辑工程',title:'剪辑工程 · 占位样本'}),
        node(meta.length?pick(/全字幕\.mp4/):edit,'screening','cut',{label:'双版对比',group:'岛屿来信',title:'岛屿来信 · 双版演示',branch:'合成测试片',version:'16 秒',flag:'已暂停',cover:p.cover,
        projectFile:edit?.path,summary:'演示路线 · 同一时间轴，有字幕与无字幕。未做正式验收。',media:clips,files:files.filter(f=>meta.some(m=>m.path===f.path)),ai:'Codex'})
      ];
      p.current='screening';
    }else{
      for(const f of files){
        const i=versions.length;
        const n=node(f,'file-'+f.path,versions.at(-1)?.id||'',{label:f.version||f.name,flag:f.missing?'待核对':f.version?'版本线索':'',summary:'按文件时间排列，继承关系未确认。'+f.evidence});
        n.liveText=!!ctx.places&&!f.missing&&isDocumentPath(f.path);
        n.previewType=isDocumentPath(f.path)?'text':formatOf(f.path)?.split('/')[0];
        n.byFileTime=true;
        if(i===files.length-1&&p.cover)n.cover=p.cover;
        versions.push(n)
      }
      p.current=versions.at(-1)?.id||'';
    }
    const offer=previewBudget();
    for(let i=versions.length-1;i>=0;i--){
      const n=versions[i];
      if(n.media.length||!n.files[0])continue;
      const plan=offer(n.files[0]);
      if(plan==='now'||!ctx.places&&i>=versions.length-32)await loadMedia(p,n);
      else n.deferred=plan==='later'
    }
    p.versions=versions;p.loaded=true;
    return syncChoices(p)
  });

  // 所有入口使用同一个历史栈。只保存导航目标，绝不切换项目文件。
  const gitHost=$('gitWorkspace'),tasksHost=$('activity'),settingsHost=$('preferences'),projectHead=$('projectHead');
  const handoffId='vc202.lastCanvas';
  const isCanvas=()=>screen==='route'||screen==='git';
  const drawing=()=>screen==='git'?'git':canvasView;
  const which=id=>all.find(p=>p.id===id);
  const history=[];
  let currentTab='library',jumping=0,started=false,restoring=false,canvasView='route',lastCanvas,
      activeInfo={},motion=null,restoreY=0,savedNode=null;
  try{lastCanvas=JSON.parse(localStorage.getItem(handoffId)||'null')}catch{}
  const recentTrees=new Map();
  const remember=()=>{
    if(!selected||!isCanvas())return;
    const tree=currentTree();
    if(ctx.places&&tree&&selected.gitPaths?.includes(tree)){
      recentTrees.set(selected.id,tree);
      selected.lastTree=tree
    }
    lastCanvas={id:selected.id,view:drawing(),tree:tree||undefined};
    try{localStorage.setItem(handoffId,JSON.stringify(lastCanvas))}catch{}
  };
  const preferred=()=>which(lastCanvas?.id)||which('canvas')||all.find(p=>!p.foldedInto);
  let reading=null;
  function beginReading(surface){
    const overlay=box(surface,'ws-reading');
    overlay.setAttribute('role','status');
    const label=h('span','',surface===gitHost?'正在读取 Git 历史…':'正在读取版本…',overlay);
    if(surface===host)host.setAttribute('aria-busy','true');
    reading={surface,overlay,label};return reading
  }
  function cancelFind(r){
    if(!r?.field)return;
    r.field.onblur=null;r.find.remove();r.field=null;r.find=null;
    if(r.ready&&r===reading)reading=null
  }
  function finishReading(r,show){
    if(!r||r!==reading)return;
    r.overlay.remove();
    if(r.surface===host)host.setAttribute('aria-busy','false');
    r.ready=true;
    if(show&&r.composing&&r.field)return;
    const field=r.field;
    const copy=show&&field&&field===document.activeElement&&!dialog.open&&cmp.hidden?
      {value:field.value,edited:r.edited,open:r.open,start:field.selectionStart,end:field.selectionEnd}:null;
    cancelFind(r);reading=null;
    if(copy){
      if(r.surface===gitHost)gitPane.focusSearch(copy);
      else routes.focusSearch(copy)
    }
  }
  // 搜索意图绑定本次打开的画布。读盘期间照常接收输入，不打断中文输入法。
  function earlySearch(r){
    if(r.field){r.field.focus();r.field.select();return}
    r.composing=r.open=r.edited=false;
    const find=r.find=box(projectHead,'ws-early-find');
    ico(find,'search');
    const field=r.field=h('input','',null,find);
    field.type='search';field.placeholder=r.surface===gitHost?'搜索存档或文件':'版本、文件、工具…';
    field.setAttribute('aria-label',field.placeholder);
    field.oninput=e=>{r.edited=true;r.open=false;if(e.isComposing)r.composing=true};
    field.addEventListener('compositionstart',()=>{r.composing=true});
    field.addEventListener('compositionend',()=>{
      if(r.field!==field)return;
      r.composing=false;r.edited=true;
      if(r.ready)setTimeout(()=>finishReading(r,true),0)
    });
    field.onkeydown=e=>{
      if(e.isComposing||e.keyCode===229)return;
      if(e.key==='Enter'){e.preventDefault();r.open=true}
    };
    field.onblur=()=>cancelFind(r);
    field.focus({preventScroll:true})
  }
  function capture(){
    if(isCanvas())return {id:'canvas',project:selected?.id,mode:drawing(),node:screen==='route'?routes.selection?.():null,
      scene:screen==='route'?routes.snapshot?.():null,tree:currentTree()};
    if(screen)return {id:screen,...activeInfo,...(screen==='tasks'?taskPane.snapshot():{})};
    return {id:currentTab,scroll:shelf?.scrollTop||0,filter,kind,phase,author,order,query}
  }
  function canLeave(){
    if(ctx.locked?.()||!cmp.hidden)return false;
    if(screen==='git'&&gitPane.busy?.()){note('Git 正在处理，请稍后切换。');return false}
    if(screen==='tasks'&&!taskPane.leave())return false;
    return true
  }
  function release(){
    const last=screen;
    finishReading(reading,false);
    if(screen==='git')gitPane.close();
    navigation?.hide();routes.close();manager.close();compare.close();
    host.replaceChildren();host.hidden=true;host.inert=false;nav.inert=false;
    gitHost.hidden=tasksHost.hidden=projectHead.hidden=true;
    page.classList.remove('ws-compare','ws-active');header.hidden=content.hidden=false;
    selected=null;screen='';activeInfo={};jumping++;
    if(last==='tasks'||last==='git')updateBadge();
  }
  function finish(nextId,auto=false,nextProject=null,tree=null){
    const prior=capture();
    if(!auto&&!canLeave())return false;
    if(started&&!restoring&&!auto&&(nextId!==prior.id||nextId==='canvas'&&
        (prior.project!==nextProject?.id||tree&&prior.tree&&prior.tree!==tree))){
      history.push(prior);if(history.length>24)history.shift()
    }
    started=true;release();return true
  }
  function animate(panel,kind='page',direction=1){
    motion?.cancel();
    if(typeof panel?.animate!=='function'||document.documentElement.dataset.motion==='reduce'||document.hidden)return;
    const slide=kind==='mode',distance=slide?22:12;
    const dx=slide?distance*direction:0,dy=slide?0:distance*direction;
    motion=panel.animate([
      {opacity:.15,transform:'translate3d('+dx+'px,'+dy+'px,0)'},
      {opacity:1,offset:.72},
      {opacity:1,transform:'translate3d(0,0,0)'}
    ],{duration:slide?300:265,easing:'cubic-bezier(.18,.74,.22,1)'})
  }
  function mount(id,project=null,info={},pageNode=host){
    if(dialog.open)dialog.close();
    if(!finish(id==='git'||id==='route'?'canvas':id,false,project,info.tree))return false;
    if(project&&ctx.places&&info.tree&&project.gitPaths?.includes(info.tree))project.lastTree=info.tree;
    if(id==='route')canvasView=info.view||'route';
    screen=id;selected=project;activeInfo=info;pageNode.hidden=false;page.classList.add('ws-active');
    header.hidden=content.hidden=true;ctx.clear();sidebar();
    if(id!=='route'&&id!=='git')animate(pageNode,'page',restoring?-1:1);
    return true
  }
  function home(){switchTo('library')}
  function switchTo(tab,pair){
    if(!restoring&&tab!==currentTab){filter='全部项目';query=kind=phase=author=''}
    if(!restoring&&!screen&&started&&tab===currentTab&&tab==='library'){
      filter='全部项目';query=kind=phase=author=''
    }
    ctx.go(tab,pair)
  }
  function back(){
    if(settingsHost.open)return prefs.dismiss();
    if(!cmp.hidden)return closeCompare({});
    if(!history.length)return home();
    const dest=history.pop(),was=jumping;
    restoring=true;
    try{
      if(dest.id==='canvas'){
        const original=which(dest.project);
        if(!original){home();note('原项目已不在列表中，请重新选择。');return}
        return route(original,dest.node,null,dest.mode,dest.tree,dest.scene)
      }
      if(dest.id==='tasks')return tasks(dest.tree,dest.taskId,dest.tab,dest.query,dest.decisionId);
      if(['pending','insights','timeline','dot','handoff'].includes(dest.id))return showManager(dest.id,which(dest.project));
      ({filter,kind,phase,author,order,query}=dest);restoreY=dest.scroll||0;
      switchTo(dest.id)
    }finally{
      if(was===jumping)history.push(dest);
      restoring=false
    }
  }
  function protect(p){ctx.protection.select(p?.id||'');switchTo('protect')}
  function tasks(path=null,taskId=null,tab='tasks',taskQuery='',decisionId=null){
    if(!mount('tasks',null,{tree:path,taskId,tab},tasksHost))return;
    return ctx.taskJump(path,taskId,{tab,decisionId,query:taskQuery,onClose:back,library:home,onUpdated:updateBadge,locate:(id,worktree)=>{
      if(!ctx.places)return route(which('canvas'),id,null,'route');
      const p=all.find(p=>p.gitPaths?.includes(worktree));
      if(!p)return note('找不到对应项目，请先核对工作树连接。');
      return route(p,id,null,'git',worktree)
    }})
  }
  const taskJump=act(async(worktree,taskId,decisionId,tab='tasks')=>{
    const ticket=jumping;
    let path=null;
    if(worktree){
      const {paths}=await call('activity',{request:{action:'projects'}});
      if(jumping!==ticket)return;
      const hits=paths.filter(p=>p===worktree||!ctx.places&&p.split(/[\\/]/).at(-1)===worktree);
      if(hits.length!==1)return note('原工作树已离线或连接有变化，请核对位置。');
      path=hits[0]
    }
    if(!path&&(taskId||decisionId))return note('此记录缺少可核对的工作树。');
    if(decisionId)return tasks(path,null,'decisions','',decisionId);
    return tasks(path,taskId||null,tab)
  });
  function projectTree(p){
    if(!p?.gitPaths?.length)return null;
    const recent=p.lastTree||recentTrees.get(p.id)||(p.id===lastCanvas?.id?lastCanvas.tree:null);
    return recent?p.gitPaths.includes(recent)?recent:null:p.gitPaths[0]
  }
  function currentTree(){
    if(screen==='tasks')return taskPane.path();
    if(screen==='git')return reading?activeInfo.tree:gitPane.currentPath();
    return projectTree(selected)
  }
  function openTask(p,n,t){
    if(t){
      if(!t.id)return note('此记录缺少任务编号，请在任务与存档里核对。');
      return taskJump(t.worktreePath||t.worktree,t.id)
    }
    if(p&&p.id!=='canvas'&&!p.gitPaths?.length)return showManager('timeline',p);
    // 共享同一提交的其它工作树也会贡献任务。只有点具体任务才跟随它的登记位置。
    return taskJump(n?.gitPath||(screen==='git'?gitPane.currentPath():projectTree(p)))
  }
  async function chooseWorktree(p,view='route'){
    if(!p||!ctx.places||!p.gitPaths?.length)return;
    const body=modal('查看工作树');
    const hint=h('p','lc-copy','正在核对连接…',body);
    const list=box(body,'ws-tree-list'),ops=bottom();
    btn(ops,'取消',()=>dialog.close());
    try{
      const online=new Set((await call('activity',{request:{action:'projects'}})).paths);
      if(!dialog.open||!body.isConnected)return;
      const current=projectTree(p);
      hint.textContent='只改变查看位置。不会切换分支、存档或修改文件。';
      let count=0;
      for(const path of p.gitPaths){
        const available=online.has(path);
        if(available)count++;
        const row=btn(list,null,()=>{
          if(!p.gitPaths.includes(path)||!available)return;
          dialog.close();route(p,null,null,view,path)
        },null,'ws-tree-choice');
        row.disabled=!available;row.title=path;row.setAttribute('aria-current',String(path===current));
        const meta=box(row,'ws-tree-meta');
        h('strong','',path.split(/[\\/]/).at(-1),meta);
        h('small','',available?(path===current?'当前查看':'查看'):'暂不可用',meta);
        h('span','',path,row)
      }
      if(!count)hint.textContent='当前没有可用的工作树。请核对原位置后重新打开，文件索引仍然保留。'
    }catch{hint.textContent='没有取得可用的工作树列表。请核对连接后重试。'}
  }
  function git(p,n){
    if(n?.commit)return route(which(p.id),n.id,null,'git',n.gitPath);
    if(!p||p.id==='canvas')return route(which('canvas'),null,null,'git');
    if(ctx.places&&p.git){
      const visit=()=>projectTree(p)?route(p,null,null,'git',projectTree(p)):chooseWorktree(p,'git');
      return p.gitPaths?.length?visit():ctx.places.gitAccess(p,false,visit);
    }
    return ctx.detail(p.id)
  }
  function settings(whichTab='appearance'){
    if(!prefs||!cmp.hidden||dialog.open||document.querySelector('dialog[open]:not(#preferences)'))return;
    // 保留原界面、选中项、表单和导航栈，迟到的文件读取不能盖住设置。
    lastRead++;navigation?.hide();
    if(screen==='git')gitPane.finishFlight();
    prefs.render(whichTab)
  }
  function archive(p){
    if(!p)return home();
    if(p.id!=='canvas')return ctx.detail(p.id);
    const body=modal('星屿便签 · 项目档案',true);
    h('h3','',p.subtitle,body);h('p','lc-copy','模拟仓的真实提交记录。打开练习仓可以进行手动 Git 操作。',body);
    for(const v of p.versions){
      const r=btn(body,v.title,()=>{dialog.close();route(p,v.id)},'tree','ws-file');label(r,v.version.slice(0,8));
    }
    const ops=bottom();btn(ops,'Git 历史',()=>{dialog.close();git(p)});btn(ops,'备份与恢复',()=>protect(p),'shield','lc-primary')
  }
  function reveal(p,n){
    if(p.id==='canvas')return call('show',{path:graph.path,file:''});
    const path=n?.projectFile||n?.files?.find(f=>/工程|源件/.test(f.role))?.path;
    if(path)return ask('showFile',{project:p.id,file:path});
    return lib('reveal',{location:p.locations[0]})
  }
  // 点击才按当前文件读取。沿用后端成员核对、文本检查和单件上限，不改动盘点记录。
  async function readCurrent(p,f){
    const body=modal(f.name||f.path),line=h('p','lc-copy','正在核对当前文稿…',body);
    const ops=bottom();btn(ops,'关闭',()=>dialog.close());
    btn(ops,'定位原件',act(()=>ask('showFile',{project:p.id,file:f.path})),'out','lc-primary');
    try{
      const raw=await bytes(p.id,f.path,32*1024*1024);
      if(!dialog.open||!body.isConnected)return;
      const {text,truncated}=textExcerpt(raw);
      const sizeChanged=Number.isSafeInteger(f.size)&&f.size!==raw.byteLength;
      line.textContent='磁盘上的当前内容'+(sizeChanged?' · 大小与上次盘点不同':'')+(truncated?' · 仅显示开头':'')+'。未更新历史线索。';
      if(text.length)h('pre','ws-read',text,body);
      else h('p','lc-copy','当前文稿为空。',body)
    }catch{
      if(dialog.open&&body.isConnected)line.textContent='当前无法安全预览。请核对原件是否在线、是否为 UTF-8 文本且不超过 32 MiB。含敏感内容的文件不会展示。'
    }
  }
  // 同一页面内也可能已经换选、换页签或点开另一个文件。迟到的读取不能覆盖新操作。
  let lastRead=0;
  function readIntent(trigger){
    const request=++lastRead,scene=jumping,mode=drawing(),picked=routes.selection?.();
    return ()=>request===lastRead&&scene===jumping&&mode===drawing()&&picked===routes.selection?.()
      &&(!trigger||trigger.isConnected)&&!dialog.open&&!settingsHost.open&&cmp.hidden
  }
  async function readFile(p,n,f,trigger){
    const accept=readIntent(trigger);
    if(!n.commit&&ctx.places&&!f.missing&&isDocumentPath(f.path))return readCurrent(p,f);
    const before=!!n.commit&&f.change==='D';
    let body,found,payload;
    try{
      payload=n.commit||p.id==='canvas'
        ?await call('blob',{path:n.commit?n.gitPath:graph.path,file:f.path,rev:n.version,before})
        :await preview(p,f,n.id)
    }catch(e){if(accept())throw e;return}
    if(!accept())return;
    if(n.commit){
      const bytes=new Uint8Array(payload);
      let text=null;
      if(bytes.length&&!bytes.includes(0))try{text=new TextDecoder('utf-8',{fatal:true}).decode(bytes.subarray(0,131072),{stream:bytes.length>131072})}catch{}
      body=modal(f.name||f.path);
      h('p','lc-copy',(before?'移除前的内容':'提交版本')+' · '+n.version.slice(0,8)+(bytes.length>131072?' · 仅显示开头':''),body);
      if(text!=null)h('pre','ws-read',text,body);
      else h('p','lc-copy','没有可以直接预览的文本。',body);
      const ops=bottom();btn(ops,'关闭',()=>dialog.close());
      btn(ops,'在 Git 历史中定位',()=>{dialog.close();git(p,n)},'tree','lc-primary');return
    }
    if(p.id==='canvas'){
      found=new TextDecoder().decode(payload);
    }else{
      if(payload&&payload.type!=='text')return compareOpen(p,[payload],0,-1);
      found=payload?.text;
    }
    body=modal(f.name||f.path);
    if(found!=null)h('pre','ws-read',found,body);
    else h('p','lc-copy','这是占位文件、文件不在原位或无法安全预览。可回到项目档案查看位置。',body);
    const ops=bottom();btn(ops,'关闭',()=>dialog.close());
    if(p.id!=='canvas'&&!f.missing)btn(ops,'定位原件',act(()=>ask('showFile',{project:p.id,file:f.path})),'out','lc-primary')
  }
  async function copy(p,n){
    if(p.id==='canvas')return call('peek',{path:graph.path,rev:n.version});
    const file=n.files.find(f=>!f.missing)?.path;
    if(!file)return archive(p);
    await ask('copyFile',{project:p.id,file});note('只导出了当前文件，完整项目请在备份中心核对。')
  }
  async function direction(p,n){
    const body=modal('设为当前方向');
    h('p','lc-copy',p.name+' · '+n.title,body);
    h('p','lc-copy','只改变发展路线的标记，不切换支线、不合并、不复工。',body);
    const ops=bottom();btn(ops,'取消',()=>dialog.close());
    btn(ops,'记录方向',act(async()=>{
      if(p.id!=='canvas')await lib('organize',{op:'note',project:p.id,note:('选定后续方向 · '+n.title).replace(/[\\/:]/g,' ').slice(0,145)});
      else await call('activity',{request:{action:'decision',path:graph.path,requestId:crypto.randomUUID(),kind:'continue',scope:n.branch,note:'选择方向 · '+n.title.slice(0,120)}});
      await setChoice(p,{current:n.id});
      dialog.close();p.current=n.id;
      for(const prev of p.versions)if(prev.flag==='当前方向')prev.flag='';
      if(!n.flag)n.flag='当前方向';
      if(p.id==='canvas'){p.subtitle=n.branch.split('-').at(-1)+' · '+n.label;if(!choices(p).cover&&n.cover)p.cover=n.cover}
      routes.open(p,n.id,canvasView);note('已记录方向，原件和主线未动。')
    }),'check','lc-primary');
  }
  let compareTrigger=null;
  function closeCompare(info){
    compare.close();updateBadge();page.classList.remove('ws-compare');host.inert=false;nav.inert=false;
    projectHead.inert=false;
    if(screen==='route')routes.resume(info?.time,info?.positions);
    sidebar();
    const trigger=compareTrigger;compareTrigger=null;
    if(trigger?.isConnected)trigger.focus({preventScroll:true})
  }
  function compareOpen(p,versions,a=0,b=-1,at,mark){
    if(!versions[a])return note('未找到可播放的版本');
    const type=versions[a].type,group=versions.filter(m=>m.type===type);
    const i=group.indexOf(versions[a]),j=group.indexOf(versions[b]);
    compareTrigger=document.activeElement;
    selected=p;host.inert=true;nav.inert=true;page.classList.add('ws-compare');
    projectHead.inert=true;$('lcRoute').textContent=p.name+'    /    '+(j>=0?'双版对比':'成果预览');
    try{compare.open(p,group,i,j,at,mark)}catch(e){closeCompare({});note(e)}
  }
  const compare=createCompare({
    host:cmp,back:closeCompare,notify:note,getMarks:marks,
    locateOriginal:ctx.places?(id,mark)=>{
      const p=which(id);
      if(!p||selected?.id!==id)return note('原项目已变化，请先核对项目位置。');
      return route(p,mark.nodeId,mark,canvasView)
    }:null,
    putMark:(project,mark)=>ask('addMark',{project,mark}),
    exportMarks:async project=>(await ask('exportMarks',{project})).path,
    reveal:v=>v.source?ask('showFile',{project:selected.id,file:v.source}):reveal(selected)
  });
  const shared={host,sharedHead:true,back,notify:note,archive,protect,task:openTask,reveal,readFile,loadMedia,touchMedia,openCopy:copy,selectRoute:direction,
    compare:compareOpen,git,edit:p=>options(p),handoff:p=>showManager('handoff',p)};
  const routes=createRoutes(shared);
  async function gather(force=false){
    const refs=await call('activity',{request:{action:'projects'}});
    const b=await call('protect',{request:{action:'protection'}});
    const arr=[];
    let unavailable=refs.unavailable||0;
    for(const p of refs.paths){
      try{
        const res=await call('activity',{request:{action:force?'refresh':'status',path:p}});
        arr.push({p,res})
      }catch{unavailable++}
    }
    const recent=await ask('historyIndex');
    for(const p of all){
      protectStatus(p,b);
      if(!p.loaded&&p.id!=='canvas'&&!p.versions.length){
        p.versions=(recent[p.id]||[]).map(f=>({id:'file-'+f.path,title:f.name,time:f.modified,summary:f.evidence,ai:'未署名',files:[f]}));
        p.current=p.versions[0]?.id;syncChoices(p);
      }
      if(p.theme==='film')await fill(p)
    }
    const latest=await ask('studioOverview');
    state.markCounts=latest.markCounts;
    const combined=await queueData(await lib('library'),b,arr,unavailable,true);
    if(force&&!unavailable){combined.checked=state.checked=await ask('inspected')}
    return combined
  }
  const manager=createManager({...shared,go:showManager,library:home,route,review:pair=>switchTo('review',pair),tasks:taskJump,
    getData:async tab=>{
      if(tab!=='pending'&&tab!=='insights')return gather(false);
      const [data,b]=await Promise.all([lib('library'),call('protect',{request:{action:'protection'}})]);
      if(tab==='insights')state.markCounts=(await ask('studioOverview')).markCounts;
      return queueData(data,b,null,0,tab==='insights')
    },check:()=>gather(true),onData:d=>{badgeRequest++;dotData=d;state.settings=d.settings;lastUpdate=Date.now();setCount()},
    saveSettings:s=>ask('settings',s),exportHandoff:async(project,body)=>(await ask('exportHandoff',{project,body})).path});
  function showManager(tab,p){
    if(!mount(tab,null,{project:p?.id}))return;
    manager.open(tab,p)
  }
  const navTo=id=>{const p=which(id);if(p)return route(p,null,null,p.id===lastCanvas?.id?lastCanvas.view:'route')};
  const searchHere=()=>{if(reading)earlySearch(reading);else if(screen==='git')gitPane.focusSearch();else if(screen==='route')routes.focusSearch();else $('wsSearch')?.focus()};
  const navigation=typeof createWorkspaceNav==='function'?createWorkspaceNav({
    chooseWorktree,
    nav,page,ico,btn,ib,box,select:navTo,go:navigate,chooseMode,goBack:back,search:searchHere,
    projectActions:(id,p)=>({archive,task:openTask,protect,handoff:v=>showManager('handoff',v),edit:options})[id](p)
  }):null;
  async function collectCanvas(p,ticket){
    await fill(p);
    if(ticket!==jumping||p.id!=='canvas')return;
    const refs=await call('activity',{request:{action:'projects'}});
    const collected=[];
    for(const path of refs.paths){
      const s=await call('activity',{request:{action:'status',path}});
      if(ticket!==jumping)return;
      collected.push(...s.tasks.map(t=>({...t,worktreePath:path})))
    }
    for(const n of p.versions)n.tasks=collected.filter(t=>t.commit===n.id||(!t.commit&&t.base===n.id))
  }
  function chooseMode(next){
    if(!selected||next===drawing()||!isCanvas())return;
    if(next==='git'&&ctx.places)return git(selected);
    if(screen==='route'&&next!=='git'&&!selected.gitPaths?.length){
      canvasView=next;
      if(reading&&!reading.ready){
        reading.label.textContent=next==='gallery'?'正在读取成果…':'正在读取版本…';
        sidebar();return
      }
      routes.changeView(next);remember();sidebar();
      animate(host,'mode',next==='gallery'?1:-1);
      return
    }
    return route(selected,null,null,next)
  }
  async function route(p,nodeId,mark,view='route',tree=null,scene=null){
    if(!p||!p.id)return home();
    if(mark&&noticeFrom==='mark'){clearTimeout(timeout);flash.hidden=true;noticeFrom=''}
    if(ctx.places){
      if(tree&&!p.gitPaths?.includes(tree)){
        note('原工作树已不在当前项目的连接中，请重新核对。');
        if(p.gitPaths?.length)return chooseWorktree(p,view);
        tree=null
      }
      tree=tree||projectTree(p);
      if(!tree&&view==='git'&&p.gitPaths?.length)return chooseWorktree(p,'git')
    }
    if(!['route','gallery','git'].includes(view)||view==='git'&&p.id!=='canvas'&&!p.gitPaths?.length)view='route';
    const same=isCanvas()&&selected?.id===p.id,oldMode=drawing();
    const surface=view==='git'?gitHost:host;
    const lastSelection=screen==='route'?routes.selection?.():null;
    if(!mount(view==='git'?'git':'route',p,{view,tree},surface))return;
    if(same&&oldMode!=='git')savedNode=lastSelection;
    if(same&&oldMode==='git'&&!nodeId&&savedNode&&!p.gitPaths?.length)nodeId=savedNode;
    if(!same)savedNode=null;
    const read=beginReading(surface),backward=restoring;
    const current=jumping;
    const fresh=()=>current===jumping&&selected===p;
    try{
      if(view==='git'){
        if(!await gitPane.open(tree||null,nodeId||null,p.gitPaths||null)){
          if(fresh()){note('当前工作树不可用，已返回项目路线。');return route(p)}
          return
        }
      }else{
        if(p.id==='canvas'&&(oldMode==='git'||nodeId&&!p.versions.some(n=>n.id===nodeId))){
          const currentGraph=await ask('seedGraph');
          if(!fresh())return;
          if(currentGraph?.commits?.length){graph=currentGraph;notesGraph(p)}
        }
        let projection=p;
        if(ctx.places&&tree&&view==='route'&&!mark&&!nodeId?.startsWith('file-')){
          const path=tree;
          try{
            const graph=await call('commit_route',{path});
            if(!fresh())return;
            const state=projectCommits(graph);
            if(state.versions.length)projection={...p,...state,commitRoute:true,routeKey:p.id+'@git:'+path};
            else note('仓库还没有提交，先显示文件线索。')
          }catch(e){if(fresh())note('暂时无法读取原工作树，先显示文件线索。'+e)}
        }
        if(projection===p)await collectCanvas(p,current);
        if(!fresh())return;
        const item=projection.versions.find(n=>n.id===nodeId||n.files?.some(f=>'file-'+f.path===nodeId));
        let checking=null;
        if(ctx.places&&mark&&item&&item.id===mark.nodeId&&item.files?.[0]?.path===mark.mediaId){
          if(item.reading)await item.reading;
          if(!fresh())return;
          checking=loadMedia(p,item,{expected:mark.fingerprint})
        }
        view=canvasView;
        routes.open(projection,item?.id,view,scene);
        finishReading(read,true);
        if(nodeId&&!item)note('未找到原节点，已保留当前项目，未切换工作树。');
        if(mark){
          if(checking){
            await checking;
            if(!fresh()||drawing()!==view||routes.selection()!==item.id||dialog.open||settingsHost.open||!cmp.hidden)return
          }
          const versions=p.versions.flatMap(n=>n.media||[]),idx=versions.findIndex(v=>v.id===mark.mediaId&&v.nodeId===mark.nodeId);
          if(idx<0||ctx.places&&!checking)note(item?.markIssue||'原版无法预览，请核对项目档案。','mark');
          else if(versions[idx].fingerprint!==mark.fingerprint)note('文件已变化，请先核对版本，未跳到其他画面。','mark');
          else compareOpen(p,versions,idx,-1,mark.time,mark)
        }
      }
      if(!fresh())return;
      finishReading(read,true);
      remember();
      if(same&&view!==oldMode)animate(surface,'mode',view==='git'?1:-1);
      else animate(surface,'page',backward?-1:1);
      if(!same)await setChoice(p,{opened:now()}).catch(e=>note('最近浏览记录未保存。'+e))
    }catch(e){
      finishReading(read,false);
      if(fresh()){home();note(e)}
    }
  }
  function start(){
    // 首屏完成时可正常初始化背后的工作区，设置弹窗由独立的对话框管理。
    const landing=prefs?.current?.startup||'last';
    const p=landing==='git'?(ctx.places?(preferred()?.gitPaths?.length?preferred():all.find(p=>p.gitPaths?.length)||preferred()):which('canvas')):preferred();
    if(ctx.places&&!all.length&&!ctx.data().roots.length){switchTo('canvas');return true}
    if(!p||landing==='library')return false;
    const tree=lastCanvas?.id===p.id&&typeof lastCanvas.tree==='string'&&(!ctx.places||p.gitPaths?.includes(lastCanvas.tree))?lastCanvas.tree:null;
    route(p,null,null,landing==='git'?'git':lastCanvas?.id===p.id?lastCanvas.view:'route',tree);
    return true
  }
  async function play(p){
    const start=jumping;
    await fill(p);
    if(jumping!==start)return;
    const items=p.versions.flatMap(n=>n.media||[]).filter(v=>v.type==='video');
    if(!items.length){note('未能核实演示视频，请在项目档案查看素材。');return}
    compareOpen(p,items,0,items.length>1?1:-1,0)
  }
  function regroup(data=ctx.data()){
    const ignored=(data?.projects||[]).filter(p=>p.ignored);
    layout=organizeProjects([...all,...ignored],state.choices);
    for(const project of all)project.foldedInto=layout.parent.get(project.id);
    if(dotData)dotData.organization={folders:layout.parent.size,repositories:layout.children.size}
  }
  async function showSeparately(p,standalone){
    await setChoice(p,{standalone});
    if(dialog.open)dialog.close();
    regroup();sidebar();
    if(!screen&&currentTab==='library')cards();
    note(standalone?'已在项目库单独显示，文件位置不变。':'已恢复自动整理。')
  }
  function childList(parent){
    const children=[...(layout.children.get(parent.id)||[])].sort((a,b)=>a.name.localeCompare(b.name,'zh-CN',{numeric:true}));
    const body=modal(parent.name+' · 子目录');
    h('p','ws-child-copy','按所属仓库自动收起，原文件和各自的版本记录都在原处。',body);
    const field=h('input','ws-child-search',null,body);field.type='search';field.placeholder='搜索子目录或工作树';field.setAttribute('aria-label',field.placeholder);
    const holder=box(body,'ws-child-list');
    function draw(){
      const q=field.value.trim().toLowerCase();
      holder.replaceChildren();
      for(const p of children){
        if(q&&![p.name,p.subtitle].join(' ').toLowerCase().includes(q))continue;
        const row=box(holder,'ws-child-row');
        const open=btn(row,null,()=>{dialog.close();route(p)},null,'ws-child-link');
        const text=box(open,'ws-child-text');
        h('strong','',p.name,text);h('small','',p.locations[0].split('/').join(' / '),text);open.title=p.subtitle;
        const separate=btn(row,'单独显示',act(async()=>{
          separate.disabled=true;
          try{await showSeparately(p,true)}finally{separate.disabled=false}
        }),null,'ws-independent');
        separate.setAttribute('aria-label','单独显示 '+p.name);
      }
      if(!holder.childElementCount)h('p','ws-child-copy','没有匹配的子目录',holder)
    }
    field.oninput=draw;draw();field.focus({preventScroll:true})
  }
  function options(p){
    const body=modal(p.name+' · 管理项目'),prefs=choices(p);
    const entry=(s,fn,i='folder')=>btn(body,s,act(async()=>{dialog.close();await fn()}),i,'ws-option');
    entry('项目档案',()=>archive(p),'paper');
    if(layout.children.has(p.id))entry('查看子目录',()=>childList(p));
    if(layout.parent.has(p.id))entry('在项目库单独显示',()=>showSeparately(p,true));
    if(prefs.standalone)entry('恢复自动整理',()=>showSeparately(p,false));
    entry('交接与统计',()=>showManager('handoff',p),'clock');
    entry('备份与恢复',()=>protect(p),'shield');
    entry('打开所在目录',()=>reveal(p),'out');
    if(ctx.places&&p.git)entry(p.gitPaths?.length?'断开 Git 连接':'连接 Git 历史',()=>{
      const off=!!p.gitPaths?.length;
      return ctx.places.gitAccess(p,off,()=>off?route(p):git(p))
    },'tree');
    entry(prefs.favorite?'取消收藏':'加入收藏',async()=>{await setChoice(p,{favorite:!prefs.favorite});home()},'star');
    entry(prefs.pin?'取消置顶':'置顶',async()=>{await setChoice(p,{pin:!prefs.pin});home()},'pin');
    entry(prefs.experiment?'移回项目库':'移到试验区',async()=>{await setChoice(p,{experiment:!prefs.experiment,archived:false});home()},'flask');
    entry(prefs.archived?'取消归档':'标为已归档',async()=>{await setChoice(p,{archived:!prefs.archived,experiment:false});home()},'archive');
    entry('选择封面',async()=>{
      const accept=readIntent();
      try{await fill(p)}catch(e){if(accept())throw e;return}
      if(!accept())return;
      const list=modal('选择封面');
      const add=(s,id)=>btn(list,s,act(async()=>{await setChoice(p,{cover:id});dialog.close();ctx.reload()}),'image','ws-option');
      add('自动选择','');
      for(const n of p.versions.filter(n=>n.cover))add(n.title,n.id)
    },'image');
  }
  function sidebar(){
    const common=all.filter(p=>!p.foldedInto&&!choices(p).archived&&!choices(p).experiment&&(ctx.places||p.order<99||choices(p).pin))
      .sort((a,b)=>Number(!!choices(b).pin)-Number(!!choices(a).pin)||([4,1,0,2,3,5].indexOf(a.order)-[4,1,0,2,3,5].indexOf(b.order))).slice(0,5);
    if(!navigation)return;
    pendingButton=navigation.pending;
    navigation.draw({id:isCanvas()?'canvas':screen||currentTab,project:selected,tree:projectTree(selected),view:drawing(),common,all,
      count:dotData?managerPending(dotData).length:0,canBack:history.length>0,showCommon:prefs?.current.common!==false});
  }
  let shelf;
  if(typeof document!=='undefined')document.addEventListener('pointerdown',e=>{
    const open=host.querySelector?.('.ws-filter[aria-expanded="true"]');
    if(open&&!open.parentNode.contains(e.target))open.click()
  });
  function contributors(p){
    const names=p.id==='canvas'?p.versions.map(n=>n.ai):p.theme==='film'?['Codex']:[];
    return names.length?[...new Set(names)]:['未署名']
  }
  function visibleRows(){
    const term=query.trim().toLowerCase(),lab=currentTab==='lab';
    const matches=all.filter(p=>{
      if(p.foldedInto&&!term&&!kind&&!phase&&!author&&filter==='全部项目')return false;
      const c=choices(p);
      if(lab!==!!c.experiment||(!lab&&(filter==='已归档')!==!!c.archived))return false;
      if(!lab&&((filter==='已收藏'&&!c.favorite)||(filter==='最近打开'&&!c.opened)))return false;
      if(kind&&p.kind!==kind||phase&&p.status!==phase)return false;
      if(author&&!contributors(p).includes(author))return false;
      return !term||[p.name,p.kind,p.latest,p.subtitle,p.lastModifiedFile,...p.locations,...(p.keywords||[]),...p.versions.map(n=>n.title),...ctx.data().notes.filter(n=>n.project===p.id).map(n=>n.note)].join(' ').toLowerCase().includes(term)
    });
    const rank=p=>choices(p).rank||0;
    return matches.sort((a,b)=>Number(!!choices(b).pin)-Number(!!choices(a).pin)||
      (filter==='最近打开'?(choices(b).opened||0)-(choices(a).opened||0):order==='名称'?a.name.localeCompare(b.name,'zh-CN'):order==='更新时间'?b.modified-a.modified:(rank(a)||1e6)-(rank(b)||1e6)||b.modified-a.modified||a.order-b.order)||a.name.localeCompare(b.name,'zh-CN'))
  }
  function cards(){
    const rows=visibleRows();
    const grid=box(null,'ws-cards'+(listMode?' ws-list':''));
    grid.style.setProperty('--cols',cols);shelf.replaceChildren(grid);
    if(!rows.length){
      const blank=box(grid,'ws-empty');
      h('h3','',query||kind||phase||author?'没有匹配的项目':currentTab==='lab'?'试验区还是空的':'这里还没有项目',blank);
      h('p','lc-muted',currentTab==='lab'?'从项目卡片的更多菜单将试验移入这里。':'试试其他关键词，或切回全部项目。',blank);
      btn(blank,'查看全部项目',()=>{kind='';home()},'library');
    }
    for(const p of rows){
      const pref=choices(p),card=box(grid,'ws-card');
      card.style.setProperty('--enter',Math.min(grid.children.length-1,5)*21+'ms');
      const open=btn(card,'',()=>route(p),'','ws-open');open.setAttribute('aria-label','打开项目 '+p.name);
      const thumb=box(open,'ws-thumb');
      if(p.cover){
        const img=h('img','',null,thumb);img.alt='';img.draggable=false;img.src=p.cover;img.loading='lazy'
      }else{
        ico(thumb,libraryFileType(p.kind,p.git));h('span','',p.git?'Git 项目':p.kind,thumb);
      }
      if(!p.cover){thumb.dataset.kind=libraryFileType(p.kind,p.git);thumb.classList.add('ws-plain')}
      const name=box(open,'ws-name');
      if(pref.pin)ico(name,'pin');
      if(pref.favorite)ico(name,'star');
      h('strong','',p.name,name);
      const sub=box(open,'ws-sub');const meta=h('span','',ctx.places?p.locations[0].split('/').join(' / '):p.subtitle,sub);meta.title=p.subtitle;
      const status=pref.archived?'已归档':p.status;
      h('small',/待|离线/.test(status)?'wait':/暂停|归档/.test(status)?'off':'',status,sub);
      if(listMode)h('span','ws-date',libraryTime(p.modified),open);
      if(p.theme==='film'){
        const playBtn=ib(card,'对比播放 '+p.name,'play',act(()=>play(p)));playBtn.classList.add('ws-play');
        h('small','ws-length','00:16',thumb)
      }
      const subCount=layout.children.get(p.id)?.length;
      if(subCount){
        const subBtn=btn(card,subCount+' 个子目录',()=>childList(p),'folder','ws-children');
        subBtn.setAttribute('aria-label','查看 '+p.name+' 的 '+subCount+' 个子目录');
        subBtn.title='按 Git 仓库自动整理，点击展开'
      }
      const more=ib(card,p.name+' 更多','more',()=>options(p));more.classList.add('ws-more');
      card.draggable=true;
      card.ondragstart=e=>{dragId=p.id;e.dataTransfer.setData('text/plain',p.name);e.dataTransfer.effectAllowed='move'};
      card.ondragover=e=>{if(dragId&&dragId!==p.id){e.preventDefault();card.classList.add('ws-drop')}};
      card.ondragend=()=>dragId=null;card.ondragleave=()=>card.classList.remove('ws-drop');
      card.ondrop=act(async e=>{
        e.preventDefault();card.classList.remove('ws-drop');
        const moved=rows.find(x=>x.id===dragId);dragId=null;
        if(!moved||moved===p)return;
        if(kind||phase||author||query||filter!=='全部项目'||order!=='默认'||!!choices(moved).pin!==!!pref.pin)return note('回到默认排序，在相同置顶分组内调整。');
        const dest=rows.indexOf(p);rows.splice(rows.indexOf(moved),1);rows.splice(dest,0,moved);
        for(const [index,item] of rows.entries())if(choices(item).rank!==index+1)await setChoice(item,{rank:index+1});
        cards()
      })
    }
  }
  function render(tab,automatic=false){
    // 用户可能在第一次扫描完成前就回到空画布。新结果应直接填充画布。
    if(ctx.places&&tab==='canvas'&&all.length){
      const ticket=jumping;
      queueMicrotask(()=>{if(ticket===jumping)navTo(preferred()?.id)});
      return true
    }
    const same=started&&!screen&&currentTab===tab;
    if(!finish(tab,automatic))return true;
    currentTab=tab;sidebar();
    if(ctx.places&&!all.length&&['canvas','library'].includes(tab)){
      header.hidden=content.hidden=true;host.hidden=false;page.classList.add('ws-active');ctx.clear();
      ctx.places.welcome(host,ctx.data(),()=>switchTo('scan'));animate(host);return true
    }
    if(!['library','lab'].includes(tab)){
      if(!same)animate(content);
      return false
    }
    const lab=tab==='lab',title=lab?'试验区':'项目库';
    header.hidden=content.hidden=true;host.hidden=false;page.classList.add('ws-active');ctx.clear();
    if(!same)animate(host,'page',restoring?-1:1);
    const intro=box(host,'ws-intro'),head=box(intro,'lc-header');
    h('h2','',title,head);
    const area=h('label','lc-search',null,head);ico(area,'search');
    const search=h('input','',null,area);search.type='search';search.id='wsSearch';search.placeholder='搜索项目';search.setAttribute('aria-label','搜索项目');
    search.value=query;
    search.oninput=()=>{query=search.value;shelf.scrollTop=0;cards()};
    h('kbd','','Ctrl F',area);
    const switches=box(head,'lc-switch');
    const toggle=mode=>{if(prefs)return prefs.update({view:mode?'list':'grid'});listMode=mode;try{localStorage.libraryView=mode?'list':'grid'}catch{}render(tab)};
    for(const [icon,text,which] of [['grid','卡片视图',false],['list','列表视图',true]]){
      const b=ib(switches,text,icon,()=>toggle(which));b.setAttribute('aria-pressed',String(which===listMode))
    }
    const filters=box(intro,'lc-filters');
    if(!lab)for(const name of ['全部项目','最近打开','已收藏','已归档']){
      const b=btn(filters,name,()=>{filter=name;render(tab)},null,'lc-tab');b.setAttribute('aria-pressed',String(filter===name))
    }
    const tool=box(filters,'ws-refine');
    const pick=btn(tool,'筛选',null,'filter','ws-filter');
    const menu=box(tool,'ws-filterbox');
    pick.setAttribute('aria-haspopup','dialog');
    menu.setAttribute('role','dialog');menu.setAttribute('aria-label','筛选项目');
    const opened=flag=>{menu.hidden=!flag;pick.setAttribute('aria-expanded',String(flag))};
    opened(false);
    pick.onclick=()=>opened(menu.hidden);
    tool.onkeydown=e=>{if(e.key==='Escape'){opened(false);pick.focus()}};
    tool.onfocusout=e=>{if(e.relatedTarget&&!tool.contains(e.relatedTarget))opened(false)};
    const caption=()=>{const num=[kind,phase,author].filter(Boolean).length;
      if(pick.querySelector?.('span'))pick.querySelector('span').textContent=num?'筛选 · '+num:'筛选';
      pick.setAttribute('aria-pressed',String(!!num))
    };
    const field=title=>{const row=h('label','ws-filter-row',null,menu);h('span','',title,row);return row};
    const changed=()=>{caption();cards()};
    const kinds=[...new Set(all.map(p=>p.kind))];
    ctx.choice(field('类型'),'筛选项目类型',[['','全部类型'],...kinds.map(s=>[s,s])],kind,v=>{kind=v;changed()});
    const states=[...new Set(all.map(p=>p.status))];
    const authors=[...new Set(all.flatMap(contributors))];
    ctx.choice(field('状态'),'筛选项目状态',[['','全部状态'],...states.map(s=>[s,s])],phase,v=>{phase=v;changed()});
    ctx.choice(field('参与者'),'筛选参与者',[['','全部 AI'],...authors.map(s=>[s,s])],author,v=>{author=v;changed()});
    const footer=box(menu,'ws-filter-footer');
    btn(footer,'重置',()=>{kind=phase=author='';for(const s of menu.querySelectorAll('select'))s.value='';changed()});
    btn(footer,'完成',()=>{opened(false);pick.focus()},null,'lc-primary');
    caption();
    const sorting=ctx.choice(tool,'项目排序',[['默认','默认排序'],['更新时间','更新时间'],['名称','项目名称']],order,v=>{order=v;cards()});
    sorting.disabled=!lab&&filter==='最近打开';
    shelf=box(host,'ws-shelf');shelf.title='';
    shelf.addEventListener('wheel',e=>{
      if(!e.ctrlKey||listMode)return;
      e.preventDefault();const c=Math.min(6,Math.max(2,cols+(e.deltaY>0?1:-1)));
      if(cols!==c){if(prefs)prefs.update({columns:c});else{cols=c;cards()}}
    },{passive:false});
    cards();if(restoreY){shelf.scrollTop=restoreY;restoreY=0}return true
  }
  if(typeof window!=='undefined')window.addEventListener('canvas-git-opened',()=>{
    if(screen==='git'&&selected){selected.lastTree=gitPane.currentPath();remember()}
  });
  if(prefs){cols=prefs.current.columns;listMode=prefs.current.view==='list'}
  else try{listMode=localStorage.libraryView==='list'}catch{}
  function preferences(next,previous){
    cols=next.columns;listMode=next.view==='list';
    if(!all.length||page.hidden)return;
    if(next.common!==previous.common)sidebar();else navigation?.highlight();
    if(next.motion!==previous.motion)motion?.cancel();
    if(next.map!==previous.map||next.accent!==previous.accent)routes.redraw?.();
    if(!screen&&['library','lab'].includes(currentTab)&&cmp.hidden){
      if(next.view!==previous.view)render(currentTab);
      else if(next.columns!==previous.columns)cards()
    }
  }
  function navigate(t,options={}){
    if(!cmp.hidden||ctx.locked?.())return;
    if(t==='settings')return settings(options.tab);
    if(settingsHost.open)return;
    if(!ctx.data()){
      if(t==='back')return;
      ctx.defer({...options,id:t});return;
    }
    if(t==='back')return back();
    if(t==='canvas'){
      if(options.project){
        const target=which(options.project);
        if(!target)return note('原项目不在当前列表中，请重新检查目录。');
        return route(target)
      }
      if(isCanvas())return;
      if(ctx.places&&!all.length)return switchTo('canvas');
      return navTo(preferred()?.id)
    }
    if(t==='tasks'){
      if(screen==='tasks'&&!options.fromSettings)return;
      return taskJump(options.path||currentTree(),null,null,options.tab==='options'?'options':'tasks')
    }
    if(t==='handoff')return showManager(t,selected||preferred());
    if(['dot','timeline','pending','insights'].includes(t))return showManager(t);
    if(t==='protect')return protect();
    switchTo(t)
  }
  function keys(e){
    if(!cmp.hidden)return true;
    if(e.isComposing||e.keyCode===229||navigation?.keys?.(e))return true;
    if(reading?.field&&e.key==='Escape'){
      cancelFind(reading);e.preventDefault();e.stopImmediatePropagation();return true
    }
    if(e.ctrlKey&&!e.altKey){
      const k=e.key.toLowerCase();
      if(k==='b'){e.preventDefault();e.stopImmediatePropagation();navigation?.toggle();return true}
      if(k==='j'){e.preventDefault();e.stopImmediatePropagation();navigate('tasks');return true}
      if(k==='f'&&(isCanvas()||!host.hidden&&!screen)){e.preventDefault();e.stopImmediatePropagation();searchHere();return true}
    }
    return !!screen
  }
  function park(){
    if(!started||!state||reading||ctx.locked()||!cmp.hidden||dialog.open||taskPane.busy()||taskPane.hasDraft())return null;
    if(!screen&&!['library','lab','canvas'].includes(currentTab))return null;
    if(settingsHost.open)return null;
    if(screen&&!['route','git','tasks'].includes(screen))return null;
    const here=capture();
    return {here,stack:history.slice(-12),git:screen==='git'?gitPane.snapshot():null}
  }
  function recall(saved){
    if(!saved?.here||started)return false;
    const {here}=saved;
    if(here.id==='canvas'&&here.project&&!which(here.project))return false;
    if(here.mode==='git')gitPane.recall(here.tree,saved.git);
    for(const item of saved.stack||[])history.push(item);
    history.push(here);back();
    return true
  }
  return {hydrate,render,preferences,navigate,start,settings,close:release,keys,park,recall,
    checkPending,syncPending:()=>{if(Date.now()-lastUpdate>15000)return updateBadge()},
    active:()=>!!screen||!cmp.hidden||document.activeElement===$('wsSearch')}
}
