'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict');
const fs=require('node:fs'),vm=require('node:vm'),path=require('node:path');
const cursor=vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../app/ui/graph-keys.js'),'utf8')+'\n;createGraphCursor');
const point=(h,x,y,...p)=>({h,x,y,p});
function graph(){
  return [
    point('甲',0,0),point('乙',1,0,'甲'),point('岔一',2,1,'乙'),point('丙',3,0,'乙'),
    point('孤立',4,2),point('岔二',5,1,'岔一'),point('合并',6,0,'丙','岔二'),
    point('另线',7,3,'丙')
  ]
}
test('方向键沿实际父线走，走回分叉再向右保持来路，选中别处后按该处的第一父线处理',()=>{
  const nodes=graph(),move=cursor();
  const next=(name,key)=>move(nodes,nodes.find(n=>n.h===name),'Arrow'+key)?.h;
  assert.equal(next('乙','Right'),'丙');
  assert.equal(next('岔二','Left'),'岔一');
  assert.equal(next('岔一','Left'),'乙');
  assert.equal(next('乙','Left'),'甲');
  assert.equal(next('甲','Right'),'乙');
  assert.equal(next('乙','Right'),'岔一');
  assert.equal(next('岔一','Right'),'岔二');
  assert.equal(next('岔二','Right'),'合并');
  assert.equal(next('合并','Left'),'丙');
  assert.equal(next('乙','Right'),'丙');
  assert.equal(next('孤立','Right'),undefined);
  assert.equal(next('合并','Right'),undefined);
  assert.equal(next('另线','Left'),'丙');
});
test('上下一次只跨一条有节点的线，反向一步回原点，收起路线后忽略不可见的旧选择',()=>{
  const move=cursor(),nodes=graph();
  const side=move(nodes,nodes[1],'ArrowDown');
  assert.equal(side.h,'岔一');
  assert.equal(move(nodes,side,'ArrowUp'),nodes[1]);
  assert.equal(move(nodes,nodes[0],'ArrowUp'),null);
  assert.equal(move(nodes,nodes[5],'ArrowLeft'),nodes[2]);
  assert.equal(move(nodes,nodes[2],'ArrowLeft'),nodes[1]);
  assert.equal(move(nodes.filter(n=>n.y!==1),nodes[1],'ArrowRight'),nodes[3]);
  assert.equal(move(nodes,nodes[3],'ArrowDown').h,'岔一');
});
test('发展路线的上下分支和主线保持一致，断链和自环停在原位',()=>{
  const nodes=graph().map(({x,y,h,p})=>({x,y:-y,id:h,w:148,h:146,n:{parent:p[0]}}));
  const move=cursor();
  assert.equal(move(nodes,nodes[1],'ArrowUp'),nodes[2]);
  assert.equal(move(nodes,nodes[2],'ArrowLeft'),nodes[1]);
  assert.equal(move(nodes,nodes[1],'ArrowRight'),nodes[2]);
  nodes[2].n.parent='不存在';
  assert.equal(move(nodes,nodes[2],'ArrowLeft'),null);
  nodes[2].n.parent=nodes[2].id;
  assert.equal(move(nodes,nodes[2],'ArrowLeft'),null);
  assert.equal(move(nodes,nodes[2],'ArrowRight'),nodes[5]);
  assert.equal(move(nodes,nodes[4],'Enter'),null)
});
