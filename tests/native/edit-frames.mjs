// Produce actual browser-model timeline splits. The Python check renders
// these exact states and checks their decoded pixels and PCM from tangd.
import core from './editor-core.mjs'
import assert from 'node:assert/strict'
const [audio,red,blue,combined]=JSON.parse(await new Promise(resolve=>{
  let buf=''
  process.stdin.setEncoding('utf8').on('data',s=>buf+=s).on('end',()=>resolve(buf))
}))
const cases=[]
function divide(name,film,times){
  const doc=structuredClone(film)
  for(const t of times){
    const item=doc.items.find(i=>i.start<t&&core.endOf(i)>t)
    assert.ok(core.split(doc,item.id,t))
  }
  cases.push({name,original:core.validateFilm(film),edited:core.validateFilm(doc)})
}
const sound=core.project('音轨')
Object.assign(core.addAudio(sound,audio,0),{fadeIn:1000,fadeOut:850})
divide('pcm',sound,[125,630,1425,1900])
for(const intro of ['fade','dissolve','wipe','zoom','slide','flash']){
  const f=core.project(intro,128,96,25)
  core.addMedia(f,red,0,undefined,0,1000)
  const i=core.addMedia(f,blue,1000,undefined,0,1800)
  Object.assign(i,{intro,introMs:800,outro:'fade',outroMs:900})
  divide(intro,f,[1200,1400,2390,2700])
}
const f=core.project('动态交叠',320,180,25)
const first=core.addMedia(f,combined)
const second=core.split(f,first.id,1000)
Object.assign(second,{intro:'dissolve',introMs:400})
core.putKey(second,0,{scale:120})
core.putKey(second,1000,{scale:140})
const mark=core.addText(f,{text:'叠化',start:200,end:750})
const head=core.overlap(f,second.id)
core.validateFilm(f)
assert.equal(mark.start,200)
assert.equal(core.total(f),1600)
assert.equal(head.start,600)
assert.equal(head.fadeIn,400)
assert.equal(f.items[0].fadeOut,400)
assert.equal(core.trackOf(f,head).transitionFor,f.tracks[0].id)
for(const ms of [600,700,800,900,999]){
  assert.equal(core.sourceTime(f.items[0],ms),ms)
  assert.equal(core.sourceTime(head,ms-600),ms+400)
}
assert.equal(core.sourceTime(second,0),1400)
assert.equal(core.tween(head,400).scale,core.tween(second,0).scale)
assert.throws(()=>core.overlap(f,head.id),/首尾相接/)
process.stdout.write(JSON.stringify({cases,overlap:f}))
