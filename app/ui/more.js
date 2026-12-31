'use strict';
/* 防丢和省事的功能：备份点、文件历史、拿回文件、小旗、合并预览、找文件、项目整理。
   画布和通用的弹窗在 app.js 里。 */
const saved=(k,v)=>{try{if(v===undefined)return JSON.parse(localStorage[k]||'null');localStorage[k]=JSON.stringify(v)}catch{return null}};
const KIND={A:'新增',M:'修改',D:'删除'};
const clock=d=>{const t=new Date(d),p=x=>String(x).padStart(2,'0'),hm=p(t.getHours())+':'+p(t.getMinutes());return t.toDateString()===new Date().toDateString()?'今天 '+hm:`${t.getFullYear()===new Date().getFullYear()?'':t.getFullYear()+'年'}${t.getMonth()+1}月${t.getDate()}日 ${hm}`};
const go2=(name,fn,parent,cls='')=>{const b=h('button','btn '+cls,name,parent);b.type='button';b.onclick=fn;return b};

/* ---------- 动手前先问一句，顺便看有没有别人正在改 ---------- */
async function sure({title,text,ok,build}){const at=repo.path;let f;
  try{f=await call('fresh',{path:at})}catch(e){if(repo.path===at&&!dlg.open)await ask({title:'无法检查项目，操作已暂停',text:String(e)});return null}
  if(repo.path!==at||dlg.open)return null;
  return ask({title,text,ok:f?'没有人在改，继续':ok,build:b=>{const get=build?.(b);
    if(f)h('p','alert',f[0]==='Git 存档记录'?'Git 正在忙，可能是 AI 正在存档。等它停下再继续。':`「${f[0]}」${f[1]<3?'刚刚':f[1]+' 秒前'}还在变，可能有 AI 正在改这个项目。等它停下再继续。`,b);
    else h('p','k','最近两分钟没有检测到其他文件改动。',b);return()=>get?.()??true}})}

/* ---------- 自动备份点 ---------- */
let autos=new Set(),spot=null; // spot：右边正在看的备份点
const loadAutos=async()=>{autos=new Set(await call('guarded').catch(()=>[]));if(repo&&gitActive())bar()};
function pickPoint(hash,all){pick(null);const p=repo.points.find(x=>x.h===hash);if(!p)return;spot={h:hash,all};
  const b=$('info'),list=all?repo.points:repo.points.filter(x=>x.p[0]===p.p[0]);b.hidden=false;b.replaceChildren();b.scrollTop=0;
  closeX(b);h('div','k',all?`全部 ${list.length} 个备份点`:'备份点，不在任何线上',b);h('h2','',clock(p.d),b);h('p','',p.s,b);
  if(list.length>1){const u=h('div','vers slim-v',null,b);list.forEach(x=>{const e=h('button','',null,u);e.setAttribute('aria-current',x===p);h('span','',clock(x.d),e);h('small','',`${x.n} 个文件`,e);e.onclick=()=>pickPoint(x.h,all)})
    u.querySelector('[aria-current=true]').scrollIntoView({block:'nearest'})}
  const n={h:p.h,s:`${clock(p.d)} 的备份点`,p:p.p,point:true},box=h('div','acts',null,b);
  btn('放出来看看',()=>peek(p.h),box);if(!repo.busy&&!repo.error){btn('从这里开一条支线',()=>askBranch(n),box);if(repo.head)btn('整个项目回到这个样子',()=>askRestore(n),box);
    if(!repo.head_sha)h('p','k','还没存过第一版。恢复前请先另存同名草稿，也可以点文件单独拿回。',b)}
  if(p.b)h('p','k',p.b,b);fileList(b,p)}
function closeX(b){const x=h('button','ghost-btn sq','✕',b);x.id='x';x.setAttribute('aria-label','关闭');x.onclick=()=>pick(null)}
/* 一次存档或备份点里改过的文件 */
function fileList(b,n){
  if(!n.n)return;
  const head=h('div','gp-file-head','文件变动',b);
  h('span','',n.n,head);
  const u=h('ul','gp-files',null,b);
  for(const [k,f] of n.f){
    const li=h('li','',null,u),t=KIND[k]||'改动';
    const a=h('button','link',null,li);a.type='button';a.title='查看改动 · '+f;
    h('b',k==='A'?'gp-added':k==='D'?'gp-deleted':'',t,a);
    h('span','',f,a);
    a.onclick=()=>look(f,t,n.h)
  }
  if(n.n>n.f.length)h('li','k','另有 '+(n.n-n.f.length)+' 个文件，可在工具中查找文件历史。',u)
}
async function peek(rev){toast('正在放到临时文件夹…',true);try{await call('peek',{path:repo.path,rev});toast('打开了，在里面随便看，不影响现在的项目')}catch(e){$('toast').hidden=true;ask({title:'没放出来',text:String(e)})}}

/* ---------- 拿回一个文件 ---------- */
async function askTake(file,rev,before,when){const name=file.split('/').pop(),at=repo.path;
  const ok=await ask({host:$('sure'),title:`拿回「${name}」`,ok:'拿回来',text:`把这个文件换成${when}的内容，别的文件都不动。\n如果当前文件有未存的改动，会先留好备份点。`});
  if(!ok||repo.path!==at)return;big.close();if(dlg.open)dlg.close();doing('take',{file,rev,before},true)}

/* ---------- 一个文件的历史 ---------- */
async function story(file,gone){const at=repo.path;big.replaceChildren();if(!big.open)big.showModal();
  const hd=h('div','lh',null,big),t=h('div','',null,hd);h('h2','',file.split('/').pop(),t);h('small','',gone?`${file}（现在已经删掉了）`:file,t);
  const tl=h('div','tl',null,hd);if(!gone)go2('在文件夹里显示',()=>reveal(file),tl);go2('关闭',()=>big.close(),tl);
  const w=h('div','two',null,big),u=h('div','vers',null,w),b=h('div','lb','正在找…',w);let vs;
  try{vs=await call('story',{path:at,file})}catch(e){b.textContent=String(e);return}
  const items=[...(gone?[]:[{now:true,s:'现在的样子',f:file}]),...vs];let turn=0;
  const show=async(v,e)=>{const me=++turn;u.querySelectorAll('button').forEach(x=>x.setAttribute('aria-current',x===e));const pane=h('div','');
    const bar=h('div','take',null,pane),body=h('div','','正在读…',pane);h('span','k',v.now?'和上次存档比':v.k==='D'?'这一次把它删掉了':'这一次改了什么',bar);
    if(!v.now){const d=v.k==='D';go2(d?'拿回删掉前的内容':'拿回这一版',()=>askTake(v.f,v.h,d,d?'删掉之前':` ${clock(v.d)} 那一版`),bar,'go')}
    b.replaceChildren(pane);b.scrollTop=0;try{await(PIC.test(v.f)?pics(body,at,v.f,KIND[v.k]||'修改',v.h||''):words(body,at,v.f,v.h||''))}catch(x){if(me===turn){body.replaceChildren();h('p','k',String(x),body)}}};
  for(const v of items){const e=h('button','',null,u);h('span','',v.s,e);h('small','',v.now?'还没存的改动也算':`${v.auto?'备份点 · ':''}${clock(v.d)}${v.k==='D'?' · 删掉':v.k==='A'?' · 新加':v.k==='R'?' · 改名':''}`,e);if(v.auto)e.className='auto';e.onclick=()=>show(v,e)}
  if(!items.length){b.textContent='没找到它的历史。';return}
  if(!vs.length)h('p','k','还没存过档，所以没有更早的版本。',u);show(items[0],u.firstChild)}
const reveal=async(file='',path=repo.path)=>{try{await call('show',{path,file})}catch(e){toast(String(e))}};

/* ---------- 找文件 ---------- */
async function askFind(){if(dlg.open)return;let all;const at=repo.path,p=call('files',{path:at});
  ask({title:'找文件',done:'关闭',build:f=>{h('p','k','点一个文件，看它改过的每一版。已经删掉的也能找到。',f);const i=h('input','',null,f);i.type='text';i.placeholder='文件名里的几个字';i.setAttribute('aria-label','文件名');const u=h('div','files found','正在数…',f),note=h('p','k','',f);
    const draw=()=>{if(!all)return;const ks=i.value.trim().toLowerCase().split(/\s+/).filter(Boolean),hit=all.filter(x=>ks.every(k=>x.l.includes(k)));u.replaceChildren();
      hit.slice(0,200).forEach(x=>{const r=h('div','r',null,u),a=h('button','n link',x.f,r);a.type='button';a.onclick=()=>story(x.f,x.gone);if(x.gone)h('em','','已删掉',r)});note.textContent=hit.length>200?`找到 ${hit.length} 个，只列了前 200 个，多打几个字能缩小范围`:`${hit.length} 个文件`};
    i.oninput=draw;i.onkeydown=e=>{if(e.key==='Enter'){e.preventDefault();u.querySelector('.n')?.click()}};
    p.then(r=>{all=[...r.now.map(f=>({f})),...r.gone.map(f=>({f,gone:true}))];all.forEach(x=>x.l=x.f.toLowerCase());draw()}).catch(e=>u.textContent=String(e))}})}

/* ---------- 小旗 ---------- */
async function askFlag(n){let i;const r=await ask({title:'插一面小旗',ok:'插上',ready:()=>i?.value.trim(),text:`给「${n.s}」做个记号，画布上一眼就能找到。`,
    build:f=>{h('label','f','写什么',f).htmlFor='fn';i=h('input','',null,f);i.id='fn';i.type='text';i.placeholder='比如：第12版交付';return()=>i.value}});if(r)doing('flag',{rev:n.h,name:r},true)}
async function askUnflag(name){if(await ask({title:`拿掉「${name}」这面小旗`,ok:'拿掉',text:'只是去掉记号，那次存档还在。'}))doing('unflag',{name},true)}

/* ---------- 合并前先看一眼 ---------- */
async function askMerge(s,t){const at=repo.path;let p;try{p=await call('plan',{path:at,source:s,target:t})}catch(e){return ask({title:'没能试合',text:String(e)})}
  if(repo.path!==at||dlg.open)return;
  if(p.clash.length){const say=`把支线「${s}」合进「${t}」。这些文件两边都改了：\n${p.clash.slice(0,30).map(f=>'- '+f).join('\n')}\n能明确判断的你来定；涉及取舍的先别动，把两边各是什么、你建议选哪个列给我看。合好后存一版。`;
    if(await ask({title:'两边改了同一个地方，先不合',ok:'复制给 AI 的话',text:'项目没有动。这几个文件要有人决定留哪边：',build:f=>{const u=h('div','files clash',null,f);p.clash.forEach(x=>h('div','r',x,u));h('p','k cnum','把下面这段发给 AI，让它来处理：',f);const a=h('textarea','',null,f);a.readOnly=true;a.rows=6;a.value=say}})){
      try{await navigator.clipboard.writeText(say);toast('复制好了，粘给 AI 就行')}catch{ask({title:'没复制成',text:'手动选中下面的话复制：\n\n'+say})}}return}
  if(p.dirty){if(await ask({title:'先存一版再合',ok:'去存档',text:`还有 ${p.dirty} 处改动没存档。先存好，免得和合进来的内容混在一起。`}))askCommit();return}
  if(p.already)return ask({title:'不用合',text:`「${s}」的内容已经都在「${t}」里了。\n如果之前撤销过这次合并，现在又想要：点当时那个合并节点，选“回到这一版”。`});
  if(await sure({title:`把「${s}」合进「${t}」`,ok:'合并',text:`会带进来 ${p.count} 次存档，「${t}」上有 ${p.n} 个文件会变。「${s}」保留不动。`,build:f=>{
      if(p.commits.length){const d=h('details','more',null,f);h('summary','',`带进来的存档`,d);p.commits.forEach(x=>h('div','',x,d));if(p.count>p.commits.length)h('div','',`还有 ${p.count-p.commits.length} 次`,d)}
      const u=h('div','files plan',null,f);p.files.forEach(([k,x])=>{const r=h('div','r',null,u);h('small','',KIND[k]||'改动',r);const a=h('button','n link',x,r);a.type='button';a.title='看看会变成什么样';a.onclick=()=>look(x,KIND[k]||'改动',p.tree,p.base)});
      if(p.n>p.files.length)h('div','r',`还有 ${p.n-p.files.length} 个没列出`,u);if(!p.n)h('div','r','文件内容没有变化，只是记一笔',u);h('p','k gap-t',`点文件名能先看改动。合完后停在「${t}」上，不满意可以撤销。`,f)}}))doing('merge',{source:s,target:t})}

/* ---------- 撤销刚才的合并或回到旧版 ---------- */
const undos=new Map();
const canUndo=()=>{const u=undos.get(repo.path);return u&&u.at===repo.head_sha&&u.head===repo.head?u:null};
async function askUndo(){const u=canUndo();if(!u)return;
  if(!await sure({title:u.name,ok:'撤销',text:`会在「${u.head}」后面加一个节点，内容变回之前的样子。${u.back!==u.head?`然后回到「${u.back}」。`:''}\n什么都不会删，支线和中间的存档都还在。`}))return;
  const at=repo.path;if(!await doing('restore',{rev:u.before}))return;undos.delete(at);bar();
  if(u.back!==u.head&&repo.path===at&&!await doing('switch',{name:u.back}))return;
  if(u.merge)toast('撤销好了。以后又想要的话，点那个合并节点，选“回到这一版”')}

/* ---------- 按改动拟一句存档说明 ---------- */
function draft(on){if(!on.length)return'';const say={修改:'改',新增:'新加',删除:'删掉'},out=[];
  const dirs=on.map(c=>c.path.split('/').slice(0,-1)),same=dirs[0].filter((d,i)=>dirs.every(x=>x.slice(0,i+1).join('/')===dirs[0].slice(0,i+1).join('/'))).pop();
  for(const k of['修改','新增','删除']){const l=on.filter(c=>c.kind===k),n=l.slice(0,2).map(c=>c.path.replace(/\/$/,'').split('/').pop()).join('、');if(l.length)out.push(l.length<3?`${say[k]} ${n}`:k==='修改'?`改 ${n} 等 ${l.length} 个文件`:`${say[k]} ${l.length} 个文件`)}
  return(same&&on.length>1?same+'：':'')+out.join('，')}

/* ---------- 从独立备份还原 ---------- */
async function askRecover(){
  if(working||dlg.open)return;
  try{
    const source=await call('pick_folder',{title:'选择版本画布备份里以 .git 结尾的项目文件夹'});
    if(!source||working||dlg.open)return;
    const parent=await call('pick_folder',{title:'选择存放位置，程序会在里面新建还原文件夹'});
    if(!parent||working||dlg.open)return;
    const ok=await ask({title:'从硬盘备份还原',ok:'新建并还原',
      text:'从 '+source+'\n还原到 '+parent+'\n\n会另建文件夹，保留原项目和备份。如果存在同名目录就停止。正式存档、小旗和备份点都会取回，未存草稿请到备份点里查看。'});
    if(!ok||working)return;
    working='正在还原备份';if(repo)bar();
    try{
      const path=await call('recover_backup',{source,parent});
      await scan(true);
      const r=repos.find(x=>x.path.toLowerCase()===path.toLowerCase());
      if(r)open(r);
      await ask({title:'已还原到新文件夹',text:path+'\n'+(r?'已取回 '+r.points.length+' 个备份点，可在备份页查看。':'请重新扫描项目。')});
    }finally{working=false;if(repo)bar()}
  }catch(e){await ask({title:'无法完成还原',text:String(e)})}
}

/* ---------- 备份 ---------- */
async function askSafe(){if(dlg.open)return;const path=repo.path;let s;try{s=await call('safe',{path})}catch(e){return ask({title:'没读到备份情况',text:String(e)})}if(dlg.open||repo.path!==path)return;
  ask({title:`「${title(repo)}」的备份`,done:'关闭',build:f=>{const a=h('section','sf',null,f),b=h('section','sf',null,f),c=h('section','sf',null,f);
    let doingIt=false,shown='',was;const key=()=>JSON.stringify([s,repo.points[0]?.h]),fill=async()=>{try{s=await call('safe',{path})}catch{}await loadAutos();draw();unprotected()};
    const tm=setInterval(async()=>{if(!a.isConnected||!dlg.open)return clearInterval(tm);if(document.hidden||doingIt||repo?.path!==path)return;try{const g=await call('signature',{path});if(was!==undefined&&g!==was)await reload(path);was=g;s=await call('safe',{path});if(!doingIt&&key()!==shown){draw();unprotected()}}catch{}},3000); // 后台留了新的，这里跟着更新
    const act=async(fn,el)=>{if(doingIt)return;doingIt=true;const t=el?.textContent;if(el){el.disabled=true;el.textContent='正在处理…'}try{const m=await fn();if(m)toast(m)}catch(e){toast(String(e))}if(el){el.disabled=false;el.textContent=t}try{if(repo.path===path)await reload(path);await fill()}catch(e){toast(String(e))}finally{doingIt=false}};
    const draw=()=>{shown=key();a.replaceChildren();b.replaceChildren();
      const l=h('label','sw',null,a),i=h('input','',null,l),t=h('div','',null,l);i.type='checkbox';i.checked=s.on;i.id='auto';h('b','','自动留备份点',t);h('p','k','改动稳定约一分钟后留一份，连续编辑时约每 10 分钟留一份。需要后台保持运行。\n排除疑似凭据、缓存和超过 20 MiB 的单个文件。保留原有备份点。',t);
      i.onchange=()=>act(()=>call('set_auto',{paths:[path],on:i.checked}));
      const others=repos.filter(r=>!r.demo&&!autos.has(r.path));const r=h('div','row l',null,a);
      go2(s.dir?'现在就备份一次':'现在就留一份',e=>act(()=>call('backup_now',{path}),e.currentTarget),r);
      const n=repo.points.length;if(n)go2(`看 ${n} 个备份点`,()=>{dlg.close();pickPoint(repo.points[0].h,true)},r);
      if(others.length>(s.on?0:1))go2(`${others.length} 个还没开的项目都打开`,e=>act(async()=>{await call('set_auto',{paths:others.map(r=>r.path),on:true});return'都打开了'},e.currentTarget),r);
      if($('activity')){h('p','k','备份点保存在当前仓库中。另存一份请到「备份与恢复」核对文件和预算。',b);if(s.trouble)h('p','alert',s.trouble,b);return}
      h('b','','抄到另一块硬盘',b);h('p','k',`这个项目的存档现在占 ${fmt(s.size)}。选好位置后，开了自动备份的项目每次有新存档都会抄一份过去，只加不删。`,b);
      if(s.dir){h('p','path',s.dir,b);const no=!s.there?'这个位置现在打不开，可能硬盘没插上。接上后会自动补抄。':s.trouble;if(no)h('p','alert',no,b);
        if(s.same_disk)h('p','alert','这个位置和项目在同一块硬盘上，硬盘坏了会一起丢。最好换到另一块硬盘或移动硬盘。',b);
        h('p','k',s.copied?`上次抄好：${clock(s.copied)}`:s.on?'还没抄过，过一会儿会自动抄':'这个项目没开自动备份，只有点“现在就备份一次”才会抄',b)}
      else if(s.trouble)h('p','alert',s.trouble,b);
      const w=h('div','row l',null,b);go2(s.dir?'换个位置…':'选一个位置…',e=>act(async()=>{const d=await call('pick_folder',{title:'选一个放备份的位置'});if(!d)return;await call('set_dir',{dir:d});return s.on?'设好了，正在抄第一份':'设好了'},e.currentTarget),w);
      if(s.dir)go2('不再抄了',e=>act(async()=>{await call('set_dir',{dir:''});return'不抄了，已经抄过去的还留着'},e.currentTarget),w)};
    let check=0;const unprotected=()=>{const id=++check;c.replaceChildren();h('b','','没被保护的',c);const m=h('div','k','正在数…',c);
    call('bare',{path}).then(x=>{if(check!==id)return;m.remove();if(x.skipped.length){
        const d=h('details','more',null,c);d.open=true;h('summary','alert',`本次备份会跳过 ${x.skipped.length} 项`,d);
        x.skipped.forEach(([file,why])=>h('div','',`${file}　${why}`,d))}
      if(!x.kinds.length&&!x.nested.length){if(!x.skipped.length)h('p','k','本次检查没有发现被排除的文件。',c);return}
      h('p','k',x.kinds.length?'下面这些按“不存”的清单跳过了，存档和备份里都没有。丢了找不回来，重要的要自己另外拷一份。':'这个项目自己的文件都能存档。里面套着单独的项目，它们各存各的，要到各自那里开备份。',c);
      const u=h('div','files kinds',null,c);x.kinds.forEach(([n,k,z])=>{const r=h('div','kr',null,u);h('span','',n,r);h('small','',`${k} 个`,r);h('small','',fmt(z),r)});
      const sect=(t,ls)=>{if(!ls.length)return;const d=h('details','more',null,c);h('summary','',t,d);ls.forEach(y=>h('div','',y,d))};
      sect(`最大的 ${x.files.length} 个文件`,x.files.map(([n,z])=>`${fmt(z)}　${n}`));sect(`${x.nested.length} 个里面单独的项目，要到各自那里存`,x.nested)}).catch(e=>m.textContent=String(e))};draw();unprotected()}})}

/* ---------- 项目列表：置顶、藏起来、打开文件夹 ---------- */
let showHidden=false;const pins=new Set(saved('pins')||[]),hides=new Set(saved('hides')||[]);
function menu(e,r){e.preventDefault();const m=$('menu');m.replaceChildren();const add=(t,f)=>{const b=h('button','',t,m);b.setAttribute('role','menuitem');b.onclick=()=>{m.hidden=true;f()}};
  const flip=(set,key)=>{set.has(r.path)?set.delete(r.path):set.add(r.path);saved(key,[...set]);list()};
  if(!r.demo)add('打开所在文件夹',()=>reveal('',r.path));if(!hides.has(r.path))add(pins.has(r.path)?'取消置顶':'置顶',()=>flip(pins,'pins'));
  add(hides.has(r.path)?'放回列表':'藏起来',()=>{const now=!hides.has(r.path);flip(hides,'hides');if(now)toast('藏起来了，在列表最下面能找回。文件没动')});
  m.hidden=false;const b=e.currentTarget.getBoundingClientRect(),x=e.clientX||b.right,y=e.clientY||b.bottom;m.style.left=Math.min(x,innerWidth-m.offsetWidth-8)+'px';m.style.top=Math.min(y,innerHeight-m.offsetHeight-8)+'px';m.firstChild.focus({preventScroll:true})}
addEventListener('pointerdown',e=>{const m=$('menu');if(!m.hidden&&!m.contains(e.target))m.hidden=true},true);
addEventListener('keydown',e=>{if(e.key==='Escape'&&!$('menu').hidden){$('menu').hidden=true;e.stopPropagation()}},true);
