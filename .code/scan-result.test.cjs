'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict');
const vm=require('node:vm'),fs=require('node:fs'),path=require('node:path');
const source=fs.readFileSync(path.join(__dirname,'../app/ui/library.js'),'utf8');
const pick=vm.runInNewContext(source.slice(source.indexOf('function singleScanProject'),source.indexOf('function libraryFileType'))+'\nsingleScanProject');
const a={id:'east',name:'读书笔记',locations:['项目盘/读书笔记']};
const b={id:'west',name:'读书笔记',locations:['项目盘-2/读书笔记']};
const current=()=>({scan:{state:'done',selected:['项目盘']},projects:[b,a],suggestions:[]});
test('整理完成后取本轮目录中唯一项目，不按同名、前缀或旧项目顺序推断',()=>{
  const d=current();assert.equal(pick(d),a);
  d.scan.selected=['项目盘-2'];assert.equal(pick(d),b);
  d.scan.selected=['项目'];assert.equal(pick(d),null);
  d.scan.selected=['项目盘','项目盘-2'];assert.equal(pick(d),null);
});
test('离线、跳过、范围待核对、未完成或已忽略的项目均不提供单项直接入口',()=>{
  for(const change of [{state:'running'},{state:'paused'},{state:'failed'},{skipped:1},{selected:[]},{warnings:['离线']}]){
    const d=current();Object.assign(d.scan,change);assert.equal(pick(d),null)
  }
  const d=current();d.suggestions=[{left:'west',right:'east'}];assert.equal(pick(d),null);
  d.projects[1]={...a,ignored:true};assert.equal(pick(d),null);
  for(const flag of ['missing','hasMissingRefs']){
    const data=current();data.projects[1]={...a,[flag]:true};assert.equal(pick(data),null);
  }
})
