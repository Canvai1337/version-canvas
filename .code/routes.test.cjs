'use strict';
const assert=require('node:assert/strict');
const test=require('node:test');
const fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const source=['ref-label.js','graph-keys.js','routes.js'].map(f=>fs.readFileSync(path.join(__dirname,'../app/ui',f),'utf8')).join('\n');
const api=vm.runInNewContext(source+'\n;({routeGraph,routeFrame,routeGroups,routeAnchor,restoreRouteAnchor,routePairPlan,routePairs,routeTreeNames,createRoutes})');
const shot=(id,type='image')=>({id,label:id,type,url:'blob:'+id,poster:'blob:p'+id});
const point=(id,parent,lane=0,extra={})=>({id,parent,lane,label:id,branch:'试-Codex-'+id,files:[],media:[shot(id)],...extra});
const demo=()=>({id:'work',name:'星屿便签',current:'计数',status:'进行中',git:true,
  versions:[point('初版'),point('搜索','初版'),point('主线','搜索',0,{milestone:true,flag:'稳定版'}),
    point('深色玻璃','主线',-1),point('复古纸张','主线',1,{flag:'已搁置'}),
    point('像素风','主线'),point('置顶','像素风'),point('计数','置顶',0,{version:'abc1234',files:[{name:'说明.md',change:'已修改'}]})]});

test('任务列表按可区分的最短路径标出同名工作树，不展示无关上级目录',()=>{
  const a='X:\\软件\\东区\\笔记\\前台',b='X:\\软件\\西区\\笔记\\前台',c='X:\\软件\\西区\\笔记\\后台';
  const names=api.routeTreeNames([undefined,a,b,c,a]);
  assert.equal(names.size,3);
  assert.equal(names.get(a),'东区 / 笔记 / 前台');
  assert.equal(names.get(b),'西区 / 笔记 / 前台');
  assert.equal(names.get(c),'后台')
});
test('发展路线沿当前版本回溯，搁置分叉不变成主线',()=>{
  const p=demo(),l=api.routeGraph(p,1230,740);
  assert.deepEqual([...l.focus],['计数','置顶','像素风','主线','搜索','初版']);
  assert.ok(l.byId.get('主线').foot);
  assert.ok(!l.byId.get('复古纸张').on);
  assert.equal(l.links.length,7);
  assert.ok(l.links.every(c=>c.from.x<c.to.x));
  p.current='复古纸张';
  const alt=api.routeGraph(p,720,620,true);
  assert.equal(alt.current.id,'复古纸张');
  assert.equal(alt.links.filter(c=>c.active).length,3);
  assert.equal(p.versions.find(n=>n.id==='主线').flag,'稳定版');
});
test('只有前后两稿时即使详情拉到最宽也不裁掉标题，不缩小字号',()=>{
  const project={demo:false,current:'后稿',versions:[point('前稿'),point('后稿','前稿')]};
  for(const width of [320,331,360,378,419,440,506,645]){
    const layout=api.routeGraph(project,width,488,true);
    for(const id of ['前稿','后稿']){
      const pose=api.routeFrame(layout,width,488,id);
      assert.equal(pose.k,1);
      assert.ok(layout.bounds.x0+pose.x>=11&&layout.bounds.x1+pose.x<=width-11);
      const [a,b]=layout.items;
      assert.ok(b.x-b.w/2-a.x-a.w/2>=16);
      assert.ok(a.w>=106&&b.w>=170)
    }
  }
});
test('不同窗口宽度和详情模式下，节点在同一支线上不会互相覆盖',()=>{
  for(const width of [416,635,920,1120,1540]){
    const graph=api.routeGraph(demo(),width,730,width<810);
    for(const item of graph.items){
      assert.ok(Number.isFinite(item.x)&&Number.isFinite(item.y));
      for(const b of graph.items)if(item.y===b.y&&item.x<b.x){
        assert.ok(item.x+item.w/2<b.x-b.w/2);
      }
    }
  }
});
test('1500 个节点的位置可精确回溯；缺父、重复和环不会卡死',()=>{
  const versions=Array.from({length:1500},(_,i)=>point('v'+i,i?'v'+(i-1):undefined));
  const a=api.routeGraph({versions,current:'v1499'},1000,620);
  assert.equal(a.focus.size,1500);assert.equal(a.links.length,1499);
  assert.ok(a.bounds.w>1500*80);
  const b=api.routeGraph({versions:[point('a','b'),point('b','a'),point('a','b'),point('c','u')],current:'a'},700,600);
  assert.equal(b.items.length,3);assert.equal(b.focus.size,2);
  const empty=api.routeGraph({},640,300);assert.equal(empty.bounds.w,0);
});
test('长文稿与提交路线默认能读，适应整图后首尾和每个分组都能找回',()=>{
  for(const [width,height] of [[354,480],[744,490],[1148,738],[1696,960]]){
    for(const commit of [true,false]){
      const versions=Array.from({length:commit?64:1500},(_,i)=>point('v'+i,i?'v'+(i-1):'',0,{commit}));
      const current=versions.at(-1).id;
      if(commit)for(const lane of [-2,-1,1,2])versions.push(point('支线'+lane,'v60',lane,{commit:true}));
      const graph=api.routeGraph({versions,current,demo:false,commitRoute:commit},width,height,width<840);
      const view=api.routeFrame(graph,width,height);
      assert.ok(view.k>=.94);
      for(const focus of [current,'v0','v22']){
        const item=graph.byId.get(focus),camera=api.routeFrame(graph,width,height,focus);
        assert.ok(camera.x+(item.x-item.w/2)*camera.k>=0);
        assert.ok(camera.x+(item.x+item.w/2)*camera.k<=width);
      }
      const map=api.routeFrame(graph,width,height,null,true);
      assert.ok(map.x+graph.bounds.x0*map.k>=0);
      assert.ok(map.x+graph.bounds.x1*map.k<=width);
      const groups=api.routeGroups(graph,map.k,'v22');
      assert.equal(groups.flatMap(g=>g.list).length,versions.length);
      assert.equal(new Set(groups.flatMap(g=>g.list.map(i=>i.id))).size,versions.length);
      assert.ok(groups.some(g=>g.point.id==='v22'));
      assert.ok(groups.every(g=>g.list.every(i=>i.lane===g.point.lane)));
    }
  }
});
test('相邻同类文件未预读、离线或超限都不得跳到更早的一份，手选时沿用明确的两份',()=>{
  const p=demo(),n=p.versions.at(-1),target=p.versions.at(-2),old=p.versions.at(-3);
  Object.assign(target,{previewType:'image',media:[],deferred:true});
  for(const state of [{deferred:true},{deferred:false,unavailable:true},{unavailable:false,files:[{missing:true}]}]){
    Object.assign(target,state);
    assert.equal(api.routePairPlan(p,n).target,target);
    assert.equal(api.routePairs(p,n),null);
    const explicit=api.routePairs(p,n,old);
    assert.equal(explicit.all[explicit.a].nodeId,n.id);
    assert.equal(explicit.all[explicit.b].nodeId,old.id)
  }
  target.previewType='audio';
  assert.equal(api.routePairPlan(p,n).target,old);
  target.parent=n.id;assert.equal(api.routePairPlan(p,n),null);
  assert.equal(api.routePairPlan(p,n,target),null)
});
test('上一版从真实父链查找，同节点双版优先并支持手选其他支线',()=>{
  const p=demo();
  const picked=p.versions.at(-1);
  let pair=api.routePairs(p,picked);
  assert.equal(pair.all[pair.a].nodeId,'置顶');assert.equal(pair.all[pair.b].nodeId,'计数');
  pair=api.routePairs(p,picked,p.versions[4]);assert.equal(pair.all[pair.b].nodeId,'复古纸张');
  picked.media=[shot('全字幕','video'),shot('无字幕','video')];
  pair=api.routePairs(p,picked,null,1);
  assert.equal(pair.all[pair.a].id,'全字幕');assert.equal(pair.all[pair.b].id,'无字幕');
  assert.equal(api.routePairs(p,picked,p.versions[4]),null);
  picked.media=[];assert.equal(api.routePairs(p,picked),null);
});

test('改变窗口和行距后保持节点的相对阅读位置，缺少锚点则沿用原视野',()=>{
  const versions=Array.from({length:80},(_,i)=>point('v'+i,i?'v'+(i-1):'',0,{commit:true}));
  versions.push(point('side','v40',1,{commit:true}));
  const project={versions,commitRoute:true,current:'v79'};
  const old=api.routeGraph(project,1190,800),next=api.routeGraph(project,580,520,true);
  for(const k of [.025,.85,1.1,2]){
    const a=old.byId.get('side'),b=next.byId.get('side');
    const ky=Math.max(.36,k);
    const pos={x:1190*.24-a.x*k,y:800*.76-a.y*ky,k};
    const saved=api.routeAnchor(old,pos,1190,800,'side');
    const after=api.restoreRouteAnchor(next,saved,580,520);
    assert.ok(Math.abs((after.x+b.x*k)/580-.24)<1e-8);
    assert.ok(Math.abs((after.y+b.y*ky)/520-.76)<1e-8);
    assert.deepEqual({...api.restoreRouteAnchor(old,saved,1190,800)},pos);
    assert.deepEqual({...api.restoreRouteAnchor(old,{...saved,id:'gone'},1190,800)},pos);
  }
});
// 只模拟 DOM 的结构，资源播放同步、绘制效果另由桌面窗口验证。
function fixture(extra={}){
  class Element{
    constructor(name){
      this.tag=name;this.children=[];this.attrs={};this.dataset={};this.style={setProperty(){}};
      this.width=100;this.clientWidth=this.offsetWidth=1024;this.height=100;this.clientHeight=710;
      this.classList={contains:c=>this.className?.split(' ').includes(c),
        add:c=>{this.className=(this.className||'')+' '+c},
        remove:(...c)=>{this.className=(this.className||'').split(' ').filter(x=>!c.includes(x)).join(' ')},
        toggle:(c,on)=>{on?this.classList.add(c):this.classList.remove(c)}};
      this.isConnected=true;this.currentTime=0;this.readyState=1;this.duration=16;this.paused=true;
    }
    get childElementCount(){return this.children.length}
    get lastChild(){return this.children.at(-1)}
    setAttribute(k,v){this.attrs[k]=v}
    removeAttribute(k){delete this.attrs[k]}
    append(e){this.children.push(e);e.parent=this}
    prepend(e){this.children=this.children.filter(v=>v!==e);this.children.unshift(e)}
    replaceChildren(...items){for(const c of this.children)c.remove();this.children=[];for(const c of items){this.append(c);c.isConnected=true}}
    remove(){if(this.parent)this.parent.children=this.parent.children.filter(n=>n!==this);this.isConnected=false}
    flatten(){return [this,...this.children.flatMap(c=>c.flatten())]}
    querySelector(q){return this.flatten().find(c=>q[0]==='.'?c.classList.contains(q.slice(1)):c.tag===q)}
    getBoundingClientRect(){return {left:0,top:0,right:this.clientWidth,width:this.clientWidth,bottom:this.clientHeight,height:this.clientHeight}}
    getContext(){return new Proxy({},{get:()=>()=>{}})}
    closest(){return null}
    pause(){this.paused=true}
    play(){this.paused=false;return Promise.resolve()}
    load(){} focus(){} select(){}
  }
  const frames=new Map(),outputs=[];
  let id=0;
  const env={AbortController,document:{createElement:t=>new Element(t),createElementNS:(_,t)=>new Element(t),
    querySelector:()=>null},window:{addEventListener(){}},ResizeObserver:class{observe(){}disconnect(){}},
    requestAnimationFrame(f){frames.set(++id,f);return id},cancelAnimationFrame(i){frames.delete(i)},devicePixelRatio:1,
    localStorage:{getItem:()=>null,setItem(){}}
  };
  const host=new Element('div');
  const flush=()=>{while(frames.size){const [i,cb]=frames.entries().next().value;frames.delete(i);cb()}};
  const callbacks={host,...extra};
  for(const name of ['notify','reveal','git','compare','openCopy','archive','task','protect','readFile'])callbacks[name]=(...args)=>outputs.push([name,...args]);
  const routes=vm.runInNewContext(source+'\n;createRoutes',env)(callbacks);
  const button=name=>host.flatten().find(e=>e.tag==='button'&&(e.attrs['aria-label']===name||e.children.some(c=>c.textContent===name)));
  const click=name=>{const b=button(name);assert.ok(b,'没有按钮 '+name);b.onclick({});flush()};
  return {host,routes,outputs,click,button,flush}
}
test('比较的读取去重，读取中换选、换页或关闭后不再覆盖用户所在页面',async()=>{
  for(const action of ['搜索','成果版本','关闭版本详情','close']){
    const p=demo(),prev=p.versions.at(-2);
    Object.assign(prev,{media:[],previewType:'image',deferred:true});
    let reads=0,release;
    const u=fixture({loadMedia:async(project,target)=>{
      assert.equal(target,prev);reads++;await new Promise(resolve=>release=resolve);
      target.media=[shot(target.id)];return target.media[0]
    }});
    u.routes.open(p,'计数');u.flush();
    const button=u.button('对比上一版');
    const first=button.onclick();button.onclick();assert.equal(reads,1);
    if(action==='close')u.routes.close();else u.click(action);
    release();await first;
    assert.ok(!u.outputs.some(row=>row[0]==='compare'));
    if(action!=='close')u.routes.close()
  }
});
test('软件详情能打开对应文件、任务和存档，关闭后仍在原图',()=>{
  const u=fixture(),p=demo();u.routes.open(p);u.flush();u.click('计数');
  u.click('说明.md');assert.equal(u.outputs.at(-1)[0],'readFile');
  u.click('任务记录');u.click('查看任务与存档');assert.equal(u.outputs.at(-1)[0],'task');
  u.click('恢复情况');u.click('进入备份与恢复');assert.equal(u.outputs.at(-1)[0],'protect');
  u.click('对比上一版');assert.equal(u.outputs.at(-1)[0],'compare');
  u.click('在新目录打开');assert.equal(u.outputs.at(-1)[0],'openCopy');
  u.click('关闭版本详情');assert.ok(u.button('计数'));
  u.click('Git 历史');assert.equal(u.outputs.at(-1)[0],'git');
  u.click('成果版本');assert.ok(u.host.querySelector('.rt-gallery'));
  u.routes.close();assert.equal(u.host.children.length,0);
});
test('初次画出、展开和收起详情，在下一帧之前都保留节点与连线',()=>{
  const u=fixture(),p=demo();
  const ready=()=>{
    assert.ok(u.host.querySelector('.rt-spot'));
    assert.ok(u.host.flatten().some(e=>e.attrs.class?.split(' ').includes('rt-track')))
  };
  u.routes.open(p);ready();u.flush();
  u.button('计数').onclick({});ready();u.flush();
  u.button('关闭版本详情').onclick({});ready();u.flush();
  u.routes.close()
});
test('连续查看相邻节点只变更选中内容，保留面板、拖动条、标题栏和可见的连线',()=>{
  const u=fixture(),p=demo();u.routes.open(p,'计数');u.flush();
  const find=cls=>u.host.querySelector('.'+cls)||u.host.flatten().find(e=>e.attrs.class?.split(' ').includes(cls));
  const names=['rt-drawer','rt-grip','rt-drawerhead','rt-track'];
  const before=names.map(find);
  const spot=id=>u.host.flatten().find(e=>e.dataset.id===id);
  const current=spot('计数'),other=spot('置顶');
  assert.ok(before.every(Boolean)&&current&&other);
  other.onclick({});u.flush();
  assert.equal(current.attrs['aria-pressed'],'false');assert.equal(other.attrs['aria-pressed'],'true');
  assert.ok(names.every((name,i)=>before[i]===find(name)));
  assert.equal(spot('置顶'),other);
  u.click('更多版本操作');u.click('打开预览');
  const [op,,versions,index]=u.outputs.at(-1);
  assert.equal(op,'compare');assert.equal(versions[index].nodeId,'置顶');
  u.routes.close()
});
test('切换视频后保留播放位置，双版对比打开后暂停内嵌播放器',()=>{
  const u=fixture(),p=demo();p.versions.at(-1).media=[shot('全字幕','video'),shot('无字幕','video')];
  u.routes.open(p,'计数');u.flush();
  const v=u.host.querySelector('video');v.onloadedmetadata();v.currentTime=7.4;
  u.click('无字幕');const b=u.host.querySelector('video');b.onloadedmetadata();assert.equal(b.currentTime,7.4);
  b.play();u.click('双版对比');assert.equal(b.paused,true);
  const [name,,all,a,c,time]=u.outputs.at(-1);assert.equal(name,'compare');
  assert.equal(all[a].label,'全字幕');assert.equal(all[c].label,'无字幕');assert.equal(time,7.4);
  u.routes.resume(8.5);assert.equal(b.currentTime,8.5);
  const position={mediaId:'无字幕',nodeId:'计数',time:9};
  for(const other of [{mediaId:'全字幕'},{nodeId:'其他'},{fingerprint:'new'}]){
    u.routes.resume(1,[{...position,...other}]);assert.equal(b.currentTime,8.5)
  }
  u.routes.resume(1,[position]);assert.equal(b.currentTime,9);u.routes.close()
});
test('成果页打开、切换和关闭详情均复用列表和已有的预览卡片',()=>{
  const u=fixture(),p=demo();
  u.routes.open(p,null,'gallery');u.flush();
  const page=u.host.querySelector('.rt-gallery'),cards=[...page.children];
  const first=cards[0],second=cards[1];
  assert.equal(cards.length,p.versions.length);
  first.onclick({});u.flush();assert.equal(first.attrs['aria-pressed'],'true');
  second.onclick({});u.flush();assert.equal(second.attrs['aria-pressed'],'true');
  assert.equal(first.attrs['aria-pressed'],'false');
  u.click('关闭版本详情');assert.equal(u.host.querySelector('.rt-gallery'),page);
  assert.ok(page.children.every((item,i)=>item===cards[i]));
  u.routes.close()
});
