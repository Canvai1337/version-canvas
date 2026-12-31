'use strict';
const test=require('node:test'),assert=require('node:assert/strict'),fs=require('node:fs'),path=require('node:path'),vm=require('node:vm');
const code=fs.readFileSync(path.resolve(__dirname,'../app/ui/app.js'),'utf8');
const symbols=vm.runInNewContext('const S=160;\n'+code.slice(code.indexOf('const BEND='),code.indexOf('const stroke='))+'\n;({clipEdge,noteSlot})');
test('纵向和横向都不可见的边不进 SVG，外侧父子之间横穿视区的水平段仍保留',()=>{
  const {clipEdge}=symbols;
  assert.equal(clipEdge(0,0,10000,50000,0,[500,1200,-100,200]),'');
  assert.equal(clipEdge(0,0,10000,50000,0,[500,1200,49900,50200]),'M500 50000H1200');
  assert.equal(clipEdge(0,0,10000,50000,1,[500,1200,-100,200]),'M500 0H1200');
  assert.equal(clipEdge(0,0,10000,0,0,[500,1200,-100,200]),'M500 0H1200');
});
test('分叉和合入曲线经过视区时保留真实曲线，截取后端点不会跳回原点',()=>{
  const {clipEdge}=symbols;
  for(const [to,from,merge,x] of [[0,50000,1,9900],[50000,0,0,0]]){
    const d=clipEdge(0,from,10000,to,merge,[x-120,x+200,1000,1800]);
    assert.ok(d.includes('C'));
    const coords=d.match(/-?\d+(?:\.\d+)?/g).map(Number);
    assert.equal(coords.length,8);
    for(const y of [coords[1],coords[3],coords[5],coords[7]])assert.ok(y>999&&y<1801);
  }
});
test('当前提交提示与别名永远不占同一行',()=>{
  const {noteSlot}=symbols;
  for(let row=0;row<12;row++)for(let i=1;i<=5;i++){
    assert.notEqual(noteSlot(row,0,true),noteSlot(row,i,true));
  }
})
test('Git 窗口和详情宽度变化后可见节点保留相对位置，拖到图外的视角不跳回当前版本',()=>{
  const change=vm.runInNewContext('const ky=k=>Math.max(k,54/170);'+
    code.slice(code.indexOf('function resizedHistory'),code.indexOf('function adaptHistory'))+'\nresizedHistory');
  const before={width:1142,height:860},after={width:418,height:435};
  const pose={k:1,x:-1029,y:410},n={x:1600,y:0};
  const small=change(pose,before,after,n);
  assert.equal(small.x+n.x,209);
  assert.ok(Math.abs(small.y/after.height-pose.y/before.height)<1e-6);
  const restored=change(small,after,before,n);
  assert.ok(Math.abs(restored.x-pose.x)<.01&&Math.abs(restored.y-pose.y)<.01);
  const free=change(pose,before,after,{x:3000,y:0});
  assert.equal(after.width/2-free.x,before.width/2-pose.x);
  assert.equal(after.height/2-free.y,before.height/2-pose.y);
  const edge=change({k:.2,x:10,y:25},before,after,{x:0,y:0});
  assert.ok(edge.x>=17&&edge.y>=82)
});
test('同一时刻即使原始时区跨日也按本机同一天分组',()=>{
  const local=vm.runInNewContext(code.slice(code.indexOf('function commitLocalTime'),code.indexOf('function draw()'))+'\ncommitLocalTime');
  assert.equal(local('2026-12-25T04:53:20+08:00'),local('2026-12-24T20:53:20Z'));
  assert.equal(local('2026-12-24T12:53:20-08:00'),local('2026-12-24T20:53:20Z'));
  assert.match(local('2026-12-24T20:53:20Z'),/^\d{4}-\d{2}-\d{2} \d{2}:\d{2}$/);
  assert.equal(local('not-a-date'),'');
});
test('只隐藏与作者标识完全相同的结尾署名，保留正文、未知来源和其他备注',()=>{
  const description=vm.runInNewContext(code.slice(code.indexOf('function commitDescription'),code.indexOf('function gitDetailState'))+'\ncommitDescription',{aiName:x=>x});
  assert.equal(description('说明正文\n\nAI: Codex',['codex']),'说明正文');
  assert.equal(description('AI: Codex\n下一段',['codex']),'AI: Codex\n下一段');
  assert.equal(description('AI: Codex',[]),'AI: Codex');
  assert.equal(description('AI: Codex 和助手',['codex']),'AI: Codex 和助手');
  assert.equal(description('事项列表\nAI: Codex\nAI: Dot',['codex','Dot']),'事项列表');
});
test('小地图同时核对支线和横坐标，极窄视区也保留可见的框',()=>{
  const camera=vm.runInNewContext('const L=170,ky=k=>Math.max(k,54/170);\n'+
    code.slice(code.indexOf('function mapViewport'),code.indexOf('function mini()'))+
    code.slice(code.indexOf('function mapPoint'),code.indexOf('function moveMap'))+
    '\n;({mapViewport,mapPoint})');
  const geo={sx:.1,sy:8,oy:8},nodes=[0,1,2,3].map(lane=>({ch:{lane},x:600}));
  assert.equal(camera.mapPoint(geo,72,24,nodes),nodes[2]);
  assert.equal(camera.mapPoint(geo,200,-30,nodes),nodes[0]);
  const a=camera.mapViewport(geo,{k:1,x:0,y:0},720,450);
  const b=camera.mapViewport(geo,{k:1,x:-300,y:-340},720,450);
  assert.ok(b.x>a.x&&b.y>a.y);
  for(const k of [.02,.58,1,2.5])for(const p of [-1e5,0,1e5]){
    const r=camera.mapViewport(geo,{k,x:p,y:p},940,520);
    assert.ok(r.w>=9&&r.h>=10&&r.x>=4&&r.y>=4&&r.x+r.w<=216.001&&r.y+r.h<=60.001);
  }
});
