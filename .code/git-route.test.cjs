'use strict';
const test=require('node:test'),assert=require('node:assert/strict');
const fs=require('node:fs'),vm=require('node:vm'),path=require('node:path');
const source=f=>fs.readFileSync(path.resolve(__dirname,'../app/ui',f+'.js'),'utf8');
const render=g=>vm.runInNewContext(source('git-route')+'\n;projectCommits(input)',{input:g});
const commit=(h,...p)=>({h,p,s:'记录 '+h,f:[['M','说明.md']],n:1,d:'2026-12-29T12:00:00Z',ai:[]});
test('只呈现真实的父关系，共同起点与合并来源可核对，不把日期当成父子关系',()=>{
  const graph={head:'main',head_sha:'e',branches:{main:'e','同一点':'e','试验':'c','孤线':'f'},flags:[['里程碑','b']],
    commits:[commit('e','d','c'),commit('a'),commit('c','b'),commit('b','a'),commit('d','b'),commit('f','missing')]};
  const out=render(graph),nodes=out.versions,byId=new Map(nodes.map(n=>[n.id,n]));
  assert.equal(nodes.length,6);
  assert.equal(out.current,'e');assert.equal(byId.get('e').branch,'main');
  assert.equal(byId.get('e').parent,'d');assert.equal(byId.get('e').parents[1],'c');
  assert.equal(byId.get('b').flag,'里程碑');
  assert.equal(byId.get('c').parent,'b');
  assert.notEqual(byId.get('c').lane,byId.get('b').lane);
  assert.equal(byId.get('f').parent,'');
  assert.equal(nodes.filter(n=>n.id==='e').length,1)
});
test('即使分支和提交很多也只展示最近的有限路线，保留当前节点和对应任务',()=>{
  const commits=[],branches={};
  for(let i=0;i<5000;i++){
    const item=commit(String(i),String(i-1));
    commits.push(item);branches['试验-'+i]=item.h
  }
  const out=render({head:'main',head_sha:'4999',branches:{...branches,main:'4999'},commits,
    tasks:[{id:'t',commit:'4999',title:'真实关联'},{id:'same',base:'4999',commit:'3200'}]});
  assert.ok(out.versions.length<=96);assert.ok(out.partial);
  assert.equal(out.versions.find(n=>n.id==='4999').tasks.length,1);
  assert.equal(out.versions.find(n=>n.id==='4999').tasks[0].id,'t');
  assert.ok(!out.versions.find(n=>n.id==='4998').flag);
});
test('提交缺失或空仓都不虚构根节点，不填入其他仓库内容',()=>{
  assert.equal(render({commits:[],branches:{}}).versions.length,0);
  const graph={head:'main',head_sha:'one',branches:{main:'one',side:'other'},commits:[commit('one','missing')]};
  const out=render(graph);
  assert.equal(out.versions[0].parent,'');assert.equal(out.versions.length,1);assert.ok(out.partial)
});
