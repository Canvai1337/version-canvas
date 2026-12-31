'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict');
const fs=require('node:fs'),vm=require('node:vm'),path=require('node:path');
const source=fs.readFileSync(path.resolve(__dirname,'../app/ui/studio.js'),'utf8');
const get=()=>vm.runInNewContext(source+'\n;({previewBudget,previewStore})',{});
test('同一项目同时打开只预读一次，目录索引变更与失败重试各自重新核对',async()=>{
  const wrap=vm.runInNewContext(source+'\nshareProjectRead');
  const project={id:'same'},pending=[];
  const read=wrap(p=>new Promise((resolve,reject)=>pending.push({p,resolve,reject})));
  const a=read(project),b=read(project),c=read({...project});
  assert.equal(a,b);assert.notEqual(c,b);assert.equal(pending.length,2);
  pending[0].reject(Error('offline'));pending[1].resolve('fresh');
  await assert.rejects(a,/offline/);assert.equal(await c,'fresh');
  const d=read(project);assert.equal(pending.length,3);
  pending[2].resolve('retried');assert.equal(await d,'retried')
});
test('显示开头不截出半个汉字，短文按原文展示',()=>{
  const {textExcerpt,isDocumentPath}=vm.runInNewContext(source+'\n;({textExcerpt,isDocumentPath})',{TextDecoder});
  assert.ok(isDocumentPath('版本/手稿.MD'));
  assert.ok(!isDocumentPath('版本/手稿.MD.exe'));
  const prefix='x'.repeat(131071);
  const excerpt=textExcerpt(Buffer.from(prefix+'末行'));
  assert.equal(excerpt.truncated,true);
  assert.equal(excerpt.text,prefix);
  assert.equal(textExcerpt(Buffer.from('短文')).text,'短文');
  assert.throws(()=>textExcerpt(Buffer.from([255])));
});
test('预读使用单次总预算，较大的文稿按需读取，跳过离线文件',()=>{
  const {previewBudget}=get(),offer=previewBudget();
  const f=(name,size,missing=false)=>({name,path:name,size,missing});
  assert.equal(offer(f('大文件.md',16*1024**2)),'later');
  assert.equal(offer(f('离线.md',128,true)),'none');
  assert.equal(offer(f('备件.dll',128)),'none');
  assert.equal(offer(f('短文.md',128)),'now');
  let bytes=128;
  for(let i=0;i<320;i++)if(offer(f(i+'.png',512*1024))==='now')bytes+=512*1024;
  assert.ok(bytes<=8*1024**2);
  assert.equal(offer(f('大于预览上限.md',33*1024**2)),'none');
  assert.equal(offer(f('大文件.mp4',512*1024**2)),'later')
});
test('预览缓存按大小和数量淘汰，访问过的文件优先留存，淘汰时释放 URL',()=>{
  const {previewStore}=get(),removed=[];
  const cache=previewStore(v=>removed.push(v.id),10,3);
  cache.put('a',{id:1},4);cache.put('b',{id:2},4);cache.get('a');
  cache.put('c',{id:3},4);
  assert.deepEqual(removed,[2]);assert.equal(cache.get('b'),undefined);
  cache.put('d',{id:4},1);cache.put('e',{id:5},1);
  assert.deepEqual(removed,[2,1]);
  cache.drop('c');cache.drop('c');assert.deepEqual(removed,[2,1,3]);
  assert.equal(cache.get('c'),undefined);
  cache.clear();assert.deepEqual(removed,[2,1,3,4,5]);
})
