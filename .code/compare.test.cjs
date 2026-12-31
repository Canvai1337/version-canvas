'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs');
const path=require('node:path');
const vm=require('node:vm');
const source=['compare-text.js','compare.js'].map(f=>fs.readFileSync(path.join(__dirname,'../app/ui',f),'utf8')).join('\n');
const c=vm.createContext({});
vm.runInContext(source+'\nthis.api=comparisonTools;',c);
const {frame,step,clock,parseClock,paired,rect,fit,peaks,mapMark,shotAt}=c.api;
const simple=v=>JSON.parse(JSON.stringify(v));

test('播放时码毫秒进位、长片和手动输入',()=>{
  assert.equal(clock(59.9999),'01:00.000');
  assert.equal(clock(14*60+.933),'14:00.933');
  assert.equal(parseClock('00:10:28.417'),628.417);
  assert.equal(parseClock('001：10.333'),70.333);
  for(const bad of ['01:60','-5','Infinity','a:30','99:00:70','1.2.3',''])assert.equal(parseClock(bad),null);
});
test('逐帧操作按固定帧率或指定时间定位，不越过片尾',()=>{
  const v={fps:30},len=16;
  assert.equal(step(v,0,-1,len),0);
  assert.equal(step(v,0,1,len),1/30);
  assert.equal(frame(v,15.999),479);
  assert.equal(frame(v,16,len),479);
  assert.equal(step(v,16,-1,len),478/30);
  assert.equal(c.api.markTime(v,16,len),479/30);
  assert.equal(c.api.markTime({...v,duration:len},16,16.1),479/30);
  assert.equal(step(v,479/30,1,len),479/30);
  const variable={frameTimes:[0,.04,.06,.1,.22,.25]};
  assert.equal(frame(variable,.183),3);
  assert.equal(step(variable,.183,1,.3),.22);
  assert.equal(step(variable,.22,-1,.3),.1);
  assert.equal(step(variable,.285,1,.3),.25);
  assert.equal(c.api.markTime(variable,.3,.3),.25);
  assert.equal(frame({},3.7),null);
});
test('两版采用有方向的起点偏移，超出范围时标记无对应画面',()=>{
  assert.deepEqual(simple(paired(0,1,3,10)),{t:4,outside:false});
  assert.deepEqual(simple(paired(1,4,3,10)),{t:1,outside:false});
  assert.deepEqual(simple(paired(0,8,3,10)),{t:10,outside:true});
  assert.deepEqual(simple(paired(1,1,3,10)),{t:0,outside:true});
});
test('反向区域批注归一化，留黑边时按实际画面计算边界',()=>{
  assert.deepEqual(simple(rect([1.2,.75],[.25,-.5])),{x:.25,y:0,w:.75,h:.75});
  assert.deepEqual(simple(fit(400,400,800,400)),{x:0,y:100,w:400,h:200});
  assert.deepEqual(simple(fit(400,200,200,400)),{x:150,y:0,w:100,h:200});
});
test('相同镜头自动对齐，不同指纹、歧义和缺失时不直接沿用旧时刻',()=>{
  const m={mediaId:'m',fingerprint:'old',shot:'S02',time:8.5,shotTime:8};
  const v={id:'m',fingerprint:'old',shots:[{id:'S01',time:0,end:3},{id:'S02',time:3,end:6}]};
  assert.equal(shotAt(v,3).id,'S02');
  assert.equal(shotAt(v,6),undefined);
  assert.equal(mapMark(m,v).time,8.5);
  v.fingerprint='new';assert.deepEqual(simple(mapMark(m,v)),{time:3.5,original:false});
  v.shots.push(v.shots[1]);assert.equal(mapMark(m,v),null);
  assert.equal(mapMark(m,{id:'other'}),null);
});
test('文字逐行标差异，插入不连带标错后面的相同行',()=>{
  const {rows,changes}=c.textAlignment('甲\r\n乙\n丙','甲\n新\n乙\n丙');
  assert.deepEqual(simple(changes),[{at:1,end:2}]);assert.deepEqual(simple(rows[1]),[-1,1]);
  assert.deepEqual(simple(peaks([-.5,.4,.2,-1],2)),[.5,1]);
});

// 只在内存模拟浏览器基础控件；真实视频编解码由独立桌面包验证。
function fake(read,prefs,extra={}){
  let ctx;
  class Element extends EventTarget {
    constructor(tag){
      super();this.tagName=tag.toUpperCase();this.children=[];this.dataset={};this.attrs={};this.style={setProperty(k,v){this[k]=v}};
      this.classList={toggle:()=>{},remove:()=>{},add:()=>{}};
      this.hidden=false;this.readyState=0;this.currentTime=0;this.duration=16;this.paused=true;
      this.isConnected=true;this.muted=false;
    }
    appendChild(e){e.parentElement=this;this.children.push(e);return e}
    insertBefore(e,next){if(!next)return this.appendChild(e);this.children.splice(this.children.indexOf(next),0,e);e.parentElement=this;return e}
    remove(){if(this.parentElement)this.parentElement.children=this.parentElement.children.filter(e=>e!==this)}
    before(e){this.parentElement.appendChild(e)}
    replaceChildren(){this.children=[]}
    removeAttribute(k){delete this.attrs[k]}
    setAttribute(k,v){this.attrs[k]=v}
    get textContent(){return this.txt||this.children.map(e=>e.textContent).join('')}
    set textContent(t){this.txt=t}
    list(){return [this,...this.children.flatMap(e=>e.list())]}
    querySelector(q){
      if(q==='[data-play]')return this.list().find(e=>e.dataset.play);
      return this.list().find(e=>e.className?.split(' ').includes(q.replace(/^\./,'')));
    }
    focus(){ctx.document.activeElement=this} blur(){ctx.document.activeElement=null;this.onblur?.()}
    setPointerCapture(i){this.pointer=i}
    getBoundingClientRect(){return {width:800,height:480,left:0,top:0}}
    getContext(){return {drawImage(){},fillRect(){}}}
    play(){this.paused=false;this.onplay?.();return Promise.resolve()}
    pause(){const run=!this.paused;this.paused=true;if(run)this.onpause?.()}
    load(){}
  }
  const host=new Element('section'),back=[],wait=[],marks=[],notices=[],exports=[];
  const doc=Object.assign(new EventTarget(),{createElement:t=>new Element(t),createElementNS:(_,t)=>new Element(t),createDocumentFragment:()=>new Element('fragment')});
  ctx=vm.createContext({canvasSettings:prefs?{current:prefs}:undefined,document:doc,window:new EventTarget(),ResizeObserver:class{observe(){} disconnect(){}},
    requestAnimationFrame:f=>wait.push(f),cancelAnimationFrame(){},AbortController,queueMicrotask});
  vm.runInContext(source,ctx);
  const panel=ctx.createCompare({
    host,back:r=>back.push(r),notify:n=>notices.push(n),getMarks:async()=>read?read(marks.slice()):marks.slice(),
    putMark:async(p,m)=>{const result={...m,id:m.id||'k1'};marks.push(result);return result},
    exportMarks:async id=>{exports.push(id);return '模拟返修清单'},...extra
  });
  const buttons=()=>host.list().filter(e=>e.tagName==='BUTTON');
  const click=(name,n=0)=>{const b=buttons().filter(e=>e.textContent===name||e.title===name)[n];assert.ok(b&&!b.disabled,'missing enabled button '+name);return b.onclick()};
  const videos=()=>host.list().filter(n=>n.tagName==='VIDEO');
  const open=async(versions,a=0,b=1,t=0)=>{panel.open({id:'p',name:'测试项目'},versions,a,b,t);await new Promise(done=>setImmediate(done))};
  return {panel,host,click,buttons,open,videos,marks,notices,back,wait,exports,
    blur:()=>ctx.window.dispatchEvent(new Event('blur')),
    focus:()=>ctx.window.dispatchEvent(new Event('focus')),
    visible:()=>doc.dispatchEvent(new Event('visibilitychange'))};
}
function mediaPair(){return ['A','B'].map((id,i)=>({id,nodeId:'n',label:id+' 版',type:'video',duration:16,url:'blob:sim'+id,fps:30,fingerprint:'fp'+i,waveform:[.1,.2,0],shots:[{id:'S01',time:0,end:16,title:'首镜'}]}))}
test('项目批注按登记文件打开未加载原版，不接受另一节点的同名媒体或失去依据的路径',async()=>{
  const opened=[];
  const u=fake(null,null,{locateOriginal:(project,m)=>opened.push([project,m.id])});
  u.marks.push({id:'old',mediaId:'A',nodeId:'other',fingerprint:'fp0',source:'user',note:'先前稿件',time:1},
    {id:'orphan',mediaId:'B',nodeId:'unknown',fingerprint:'fp1',source:'user',note:'未登记',time:3});
  u.panel.open({id:'p',name:'项目',versions:[{id:'other',files:[{path:'A',name:'同名的原稿'}]}]},mediaPair(),0,1,0);
  await new Promise(done=>setImmediate(done));await u.click('批注 2');
  assert.match(u.host.textContent,/同名的原稿/);
  assert.ok(u.buttons().some(n=>n.textContent==='原版本未找到'&&n.disabled));
  await u.click('打开原版');
  assert.deepEqual(opened,[['p','old']]);assert.equal(u.back.length,1)
});
test('双版只听一路，保留起点，逐帧、单画面和返回位置可用',async()=>{
  const u=fake();await u.open(mediaPair(),0,1,2);
  const [a,b]=u.videos();for(const m of [a,b]){m.readyState=2;m.onloadedmetadata()}
  assert.equal(a.currentTime,2);assert.equal(b.currentTime,2);
  assert.equal(a.muted,false);assert.equal(b.muted,true);
  u.click('静音');assert.equal(a.muted,true);assert.equal(b.muted,false);
  u.click('下一帧 · →');assert.equal(a.currentTime,61/30);assert.equal(a.currentTime,b.currentTime);
  u.click('分割线');assert.ok(u.host.querySelector('.cp-split'));
  u.click('叠化');assert.ok(u.host.querySelector('.cp-fader'));
  u.click('单画面');u.click('切换 A');
  u.click('返回画布');assert.equal(u.back[0].time,61/30);assert.equal(u.host.hidden,true);
});
test('两侧独立时交换来源，返回位置跟随文件、节点和摘要，不跟随左右槽位',async()=>{
  const u=fake();await u.open(mediaPair(),0,1,2);
  for(const m of u.videos()){m.readyState=2;m.onloadedmetadata()}
  u.click('同步播放');const bar=u.host.list().filter(n=>n.className?.includes('cp-local'))[1];
  bar.value=50;bar.oninput();
  const select=u.host.querySelector('.cp-pick');select.value='1';select.onchange();
  const [a,b]=u.videos();for(const m of [a,b]){m.readyState=2;m.onloadedmetadata()}
  assert.equal(a.currentTime,8);assert.equal(b.currentTime,2);
  u.click('返回画布');
  assert.deepEqual(simple(u.back[0].positions),[
    {mediaId:'B',nodeId:'n',fingerprint:'fp1',time:8},
    {mediaId:'A',nodeId:'n',fingerprint:'fp0',time:2}
  ])
});
test('解除同步可以单独定位，重新对齐保持偏移，导出本地批注',async()=>{
  const u=fake();await u.open(mediaPair(),0,1,2);
  const [a,b]=u.videos();for(const m of [a,b]){m.readyState=2;m.onloadedmetadata()}
  u.click('同步播放');const bar=u.host.list().filter(n=>n.className?.includes('cp-local'))[1];
  bar.value=50;bar.oninput();assert.equal(a.currentTime,2);assert.equal(b.currentTime,8);
  u.click('设为对齐点');u.click('下一帧 · →');
  assert.ok(Math.abs(b.currentTime-a.currentTime-6)<1e-7);
  u.click('标记此处');const input=u.host.list().find(n=>n.tagName==='TEXTAREA');
  input.value='用户自写的文字';await u.click('保存批注');
  assert.equal(u.marks[0].shot,'S01');assert.equal(u.marks[0].frame,61);assert.equal(u.marks[0].mediaId,'A');
  await u.click('导出返修清单');assert.deepEqual(u.exports,['p']);
  await u.click('标记已处理');assert.equal(u.marks[1].state,'resolved');
  u.click('回跳');assert.equal(a.currentTime,61/30);u.panel.close();
});
test('万行长稿的增改删各定位一次，换行符不同不影响对齐',()=>{
  const lines=Array.from({length:12000},(_,i)=>'第'+i+'行');
  const revised=lines.slice();revised.splice(11994,1);revised[6000]='另一句';revised.splice(55,0,'新增');
  const a=c.textAlignment(lines.join('\r\n'),revised.join('\n'));
  assert.equal(a.coarse,false);
  assert.deepEqual(simple(a.changes.map(h=>a.rows[h.at])),[[-1,55],[6000,6001],[11994,-1]]);
  assert.deepEqual(simple(a.rows.at(-1)),[11999,11999]);
  assert.deepEqual(simple(a.rows[6002]),[6001,6002]);
  const b=c.textAlignment('甲\n乙\n'.repeat(22000),'甲\n新\n乙\n'+'甲\n乙\n'.repeat(21999));
  assert.equal(b.changes.length,1);
  assert.deepEqual(simple(b.rows[b.changes[0].at]),[-1,1]);
  const cut=c.textAlignment('一\n'.repeat(8000),'二\n'.repeat(8000));
  assert.equal(cut.coarse,true);assert.deepEqual(simple(cut.changes),[{at:0,end:8000}])
});
test('增删、空行和重复文本对齐后都可原样读回，不得漏行或把不相等的内容标成相同',()=>{
  let seed=109;
  const rand=n=>{seed=(Math.imul(seed,1664525)+1013904223)>>>0;return seed%n};
  for(let trial=0;trial<70;trial++){
    const count=trial<60?22:2400;
    const a=Array.from({length:count},()=>String(rand(13))),b=a.slice();
    for(let i=0;i<count/5;i++)b.splice(rand(b.length),rand(4),...Array.from({length:rand(4)},()=>rand(2)?'':String(rand(40))));
    const view=c.textAlignment(a.join('\n'),b.join('\n'));
    for(const i of [0,1])assert.deepEqual(simple(view.rows.map(pair=>pair[i]).filter(n=>n!==-1)),view.lines[i].length?Array.from({length:view.lines[i].length},(_,j)=>j):[]);
    const marked=new Set();
    for(const {at,end} of view.changes)for(let j=at;j<end;j++)marked.add(j);
    view.rows.forEach(([x,y],j)=>{if(!marked.has(j))assert.equal(a[x],b[y])});
  }
});
test('文本、静态图片和单版无法解码的入口不误播',async()=>{
  const u=fake();await u.open([{type:'text',text:'A'},{type:'text',text:'B'}]);
  assert.ok(u.host.querySelector('.cp-change'));u.panel.close();
  await u.open([{type:'image',url:'blob:1'},{type:'image',url:'blob:2'}]);
  assert.ok(u.host.querySelector('.cp-image'));
  await u.open([{type:'video',url:'',label:'缺失'}],0,-1);
  assert.ok(u.host.querySelector('.cp-fallback'));u.panel.close();
});
test('框选按可见矩形换算，保留已写内容与提交时的画面证据',async()=>{
  const u=fake();await u.open(mediaPair(),0,1,4);
  const [source]=u.videos();source.readyState=2;source.videoWidth=960;source.videoHeight=540;source.onloadedmetadata();
  u.click('标记此处');
  const input=u.host.list().find(n=>n.tagName==='TEXTAREA');input.value='修改这个区域';input.oninput();
  u.click('框选画面区域');
  const stage=u.host.querySelector('.cp-panel');
  stage.onpointerdown({button:0,pointerId:7,clientX:200,clientY:127.5,preventDefault(){}});
  stage.onpointermove({clientX:500,clientY:200});stage.onpointerup({clientX:600,clientY:352.5});
  await u.click('保存批注');
  assert.equal(u.marks[0].note,'修改这个区域');assert.equal(u.marks[0].time,4);
  assert.deepEqual(simple(u.marks[0].region),{x:.25,y:.25,w:.5,h:.5});
  assert.equal(u.marks[0].fingerprint,'fp0');assert.equal(u.marks[0].nodeId,'n');u.panel.close();
});
test('音频可独听，失去解码器时保留单边提示',async()=>{
  const u=fake();await u.open(mediaPair().map(v=>({...v,type:'audio'})));
  const audio=u.host.list().filter(n=>n.tagName==='AUDIO');assert.equal(audio.length,2);
  for(const a of audio){a.readyState=2;a.onloadedmetadata()}
  assert.equal(audio.filter(a=>!a.muted).length,1);
  audio[1].onerror();assert.ok(u.host.querySelector('.cp-fallback'));
  assert.equal(audio[0].muted,false);
  u.panel.close();assert.ok(audio.every(a=>a.paused));
});
test('播放时切换音源不会同时解除两路静音，隐藏页释放播放器',async()=>{
  const u=fake();await u.open(mediaPair());
  const [a,b]=u.videos();
  for(const e of [a,b]){e.readyState=2;e.onloadedmetadata()}
  await u.click('播放 · 空格');assert.equal(a.paused,false);assert.equal(b.paused,false);
  await u.click('静音');assert.equal(a.muted,true);assert.equal(b.muted,false);
  u.panel.close();assert.equal(a.paused,true);assert.equal(b.paused,true);
});

const flush=()=>new Promise(done=>setImmediate(done));
const suggestion={id:'dot',mediaId:'A',nodeId:'n',source:'suggestion',fingerprint:'fp0',time:4,frame:120,shot:'S01',shotTime:0,note:'工具补充',state:'open'};
test('展开列表和切回窗口可读到外部建议，保持双路播放并显示已处理状态',async()=>{
  const u=fake();await u.open(mediaPair(),0,1,6.5);
  const [a,b]=u.videos();for(const media of [a,b]){media.readyState=2;media.onloadedmetadata()}
  await u.click('播放 · 空格');
  const scrub=u.host.querySelector('.cp-scrub');
  u.marks.push(suggestion);
  await u.click('批注 0');
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 1');
  assert.match(u.host.textContent,/工具建议.*工具补充/);
  assert.equal(u.host.querySelector('.cp-pin').dataset.state,'open');
  u.host.querySelector('.cp-scroll').scrollTop=55;
  u.marks.push({...suggestion,state:'resolved'},{...suggestion,id:'person',source:'user',note:'用户意见'});
  u.focus();await flush();
  assert.equal(u.host.querySelector('.cp-scroll').scrollTop,55);
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 2');
  assert.match(u.host.textContent,/已处理.*工具建议.*个人批注.*用户意见/);
  assert.equal(u.host.querySelector('.cp-pin').dataset.state,'resolved');
  assert.equal(u.host.querySelector('.cp-scrub'),scrub);
  for(const [i,media] of [a,b].entries()){
    assert.equal(u.videos()[i],media);assert.equal(media.paused,false);assert.equal(media.currentTime,6.5);
  }
  u.panel.close();
});
test('恢复可见时只更新批注图层，保留编辑框和正在输入的草稿',async()=>{
  const u=fake();await u.open(mediaPair());
  u.click('标记此处');
  const input=u.host.list().find(n=>n.tagName==='TEXTAREA');input.value='草稿未提交';input.oninput();
  u.marks.push(suggestion);u.visible();await flush();
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 1');
  assert.equal(u.host.list().find(n=>n.tagName==='TEXTAREA'),input);
  assert.equal(input.value,'草稿未提交');
  await u.click('保存批注');await flush();
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 2');
  assert.match(u.host.textContent,/个人批注.*草稿未提交/);u.panel.close();
});
test('延迟到达的旧批注不覆盖手动处理、更新的读取或重开的页面',async()=>{
  const queue=[];let delay=false;
  const u=fake(rows=>delay?new Promise(resolve=>queue.push(()=>resolve(rows))):rows);
  u.marks.push(suggestion);await u.open(mediaPair());await u.click('批注 1');
  delay=true;u.focus();await u.click('标记已处理');
  queue.shift()();await flush();
  assert.equal(u.host.querySelector('.cp-pin').dataset.state,'resolved');
  assert.match(u.host.textContent,/重新打开/);
  u.focus();u.marks.push({...suggestion,id:'dot2',note:'新建议'});u.focus();
  queue.pop()();await flush();queue.pop()();await flush();
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 2');
  assert.match(u.host.textContent,/新建议/);
  u.focus();delay=false;u.marks.length=0;await u.open(mediaPair());
  queue.pop()();await flush();
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 0');u.panel.close();
});
test('16 秒视频播放完毕仍可在最后一个镜头落笔并回跳最后一帧',async()=>{
  const u=fake(),versions=mediaPair();
  versions[0].shots=[{id:'S04',time:12,end:16,title:'尾镜'}];await u.open(versions);
  const [a,b]=u.videos();for(const media of [a,b]){media.readyState=2;media.onloadedmetadata();media.currentTime=16}
  a.onended();assert.equal(u.host.querySelector('.cp-frame').textContent,'第 479 帧');
  u.click('标记此处');u.host.list().find(n=>n.tagName==='TEXTAREA').value='尾帧';
  await u.click('保存批注');const [m]=u.marks;
  assert.equal(m.frame,479);assert.equal(m.time,479/30);assert.equal(m.shot,'S04');assert.equal(m.shotTime,12);
  u.click('回跳');assert.equal(a.currentTime,479/30);assert.equal(b.currentTime,479/30);u.panel.close();
});

test('预览偏好同步两路默认速度和静音；切换窗口后暂停，不重置时间',async()=>{
  const u=fake(null,{muted:true,speed:1.5,blur:true,waveform:false});
  await u.open(mediaPair(),0,1,4);
  const [a,b]=u.videos();
  for(const v of [a,b]){v.readyState=2;v.onloadedmetadata();assert.equal(v.defaultPlaybackRate,1.5);assert.equal(v.playbackRate,1.5);assert.equal(v.muted,true)}
  await u.click('播放 · 空格');
  assert.equal(a.paused,false);u.blur();
  assert.equal(a.paused,true);assert.equal(b.paused,true);assert.equal(a.currentTime,4);
  u.panel.close()
});
test('从管理中心打开精确批注，按原版本和时间落点',async()=>{
  const u=fake(),pair=mediaPair(),m={id:'note-2',mediaId:pair[1].id,fingerprint:pair[1].fingerprint,time:5.5,nodeId:'n',shot:'S02',frame:165,state:'open'};
  u.marks.push(m);u.panel.open({id:'p',name:'项目'},pair,1,-1,m.time,m);
  await new Promise(resolve=>setImmediate(resolve));
  const [video]=u.videos();video.readyState=2;video.onloadedmetadata();
  assert.equal(video.src,pair[1].url);
  assert.equal(video.currentTime,5.5);
  assert.equal(u.host.querySelector('.cp-notes').textContent,'批注 1');
  u.panel.close()
});

test('变帧率分数秒截到微秒后仍落在目标帧，不把偏移累加到下次步进',()=>{
  const v={frameTimes:Array.from({length:120},(_,i)=>i<30?i/15:2+(i-30)/30)};
  for(let i=1;i<119;i++){
    const physical=Math.floor(c.api.decodeAt(v,v.frameTimes[i],5)*1e6)/1e6;
    assert.ok(physical>=v.frameTimes[i]&&physical<v.frameTimes[i+1]);
    assert.equal(step(v,physical,1,5),v.frameTimes[i+1]);
  }
  assert.equal(c.api.decodeAt(v,1.61,5),1.61);
  assert.equal(c.api.decodeAt(v,5,5),5);
});

test('误点遮罩或返回画布时保留文字，必须明确放弃才能关掉草稿',async()=>{
  const u=fake();await u.open(mediaPair());
  u.click('标记此处');
  const field=u.host.list().find(n=>n.tagName==='TEXTAREA');
  field.value='这条意见还没写完';field.oninput();
  u.host.querySelector('.cp-shade').onclick();
  assert.equal(u.host.querySelector('.cp-drawer').hidden,false);
  assert.ok(u.host.querySelector('.cp-draft-guard'));
  u.click('继续编辑');assert.equal(field.value,'这条意见还没写完');
  u.click('返回画布');assert.equal(u.back.length,0);
  u.click('放弃本次填写');assert.equal(u.back.length,1);
  assert.equal(u.marks.length,0);
});
test('标注框选期间指针被取消，文字和原版选择仍可继续编辑',async()=>{
  const u=fake();await u.open(mediaPair());
  const [v]=u.videos();v.readyState=2;v.videoWidth=960;v.videoHeight=540;v.onloadedmetadata();
  u.click('标记此处');let field=u.host.list().find(n=>n.tagName==='TEXTAREA');
  field.value='请保留这段文字';field.oninput();u.click('框选画面区域');
  const stage=u.host.querySelector('.cp-panel');
  stage.onpointerdown({button:0,pointerId:3,clientX:200,clientY:137,preventDefault(){}});
  stage.onpointercancel();
  assert.equal(u.host.querySelector('.cp-drawer').hidden,false);
  field=u.host.list().find(n=>n.tagName==='TEXTAREA');assert.equal(field.value,'请保留这段文字');
  await u.click('保存批注');assert.equal(u.marks[0].mediaId,'A');assert.equal(u.marks[0].note,'请保留这段文字');
  u.panel.close();
})
