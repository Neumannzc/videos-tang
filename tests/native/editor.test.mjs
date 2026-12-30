// Shared editor contracts from the reference suite, exercised without the legacy backend.
import {test} from 'node:test'
import assert from 'node:assert/strict'
import core from './editor-core.mjs'

test('[EDIT-01] 非破坏性切分、速度坡度、关键帧、反向字幕、锁轨及三种字幕交换',()=>{
  const f=core.project('模型'),a={id:core.uid(),title:'片段',file:'test.mov',sha:'f'.repeat(64),duration:9000,width:640}
  const i=core.addMedia(f,a)
  core.retime(f,i,.5,2.5)
  i.reverse=true
  core.putKey(i,0,{x:18,opacity:65});core.putKey(i,i.length,{x:-42,opacity:100})
  const ref=structuredClone(i)
  core.split(f,i.id,2475)
  core.validateFilm(f)
  assert.equal(core.total(f),6000)
  for(const item of f.items)for(let s=0;s<item.length;s+=125){
    assert.ok(Math.abs(core.sourceTime(ref,s+item.start)-core.sourceTime(item,s))<.002)
    assert.ok(Math.abs(core.tween(ref,s+item.start).x-core.tween(item,s).x)<.002)
  }
  const sub=[{start:1200,end:3100,text:'中文，第一行\nsecond line'},{start:4100,end:4800,text:'下一条'}]
  for(const format of ['srt','ass','vtt'])assert.deepEqual(core.parseSubtitles(core.serializeCues(sub,format)),sub)
  const map=core.remapCues(ref,sub)
  assert.equal(map[0].text,sub[1].text)
  assert.ok(Math.abs(core.sourceTime(ref,map[0].end)-4100)<2)
  const text=core.addText(f,sub[0])
  core.trackOf(f,text).locked=true
  core.removeRange(f,1000,3000)
  core.validateFilm(f)
  assert.equal(core.total(f),4000)
  assert.equal(text.start,1200)
  assert.throws(()=>core.validateFilm({...f,items:[...f.items,text]}),/不匹配/)
  assert.throws(()=>core.parseSubtitles('空的'))
})
const stock=()=>({id:core.uid(),file:'镜头.mp4',title:'镜头',sha:'7'.repeat(64),duration:4200,width:320,height:180})
function checkSection(f,times){
  for(const t of times){
    const i=f.items.find(i=>t>i.start&&t<core.endOf(i))
    assert.ok(core.split(f,i.id,t))
    core.validateFilm(f)
  }
  return core.validateFilm(JSON.parse(JSON.stringify(f)))
}
test('[EDIT-04] 多次切分后，速度坡度、倒放与缓入缓出、保持和线性关键帧逐点一致',()=>{
  for(const reverse of [true,false])for(const ease of ['smooth','linear','hold']){
    const f=core.project('分段'),i=core.addMedia(f,stock())
    core.retime(f,i,.25,1.75)
    i.reverse=reverse
    core.putKey(i,0,{x:-25,opacity:40,gain:150},ease)
    core.putKey(i,3000,{x:75,opacity:100,gain:20},ease)
    core.putKey(i,4200,{x:50,opacity:25,gain:40},ease)
    const initial=structuredClone(i)
    const doc=checkSection(f,[830,2375,1320,3000,3500,4145])
    for(const item of doc.items)for(let t=0;t<=item.length;t+=7){
      const ms=item.start+t,a=core.tween(initial,ms),b=core.tween(item,t)
      assert.ok(Math.abs(core.sourceTime(initial,ms)-core.sourceTime(item,t))<.001)
      for(const k of ['x','opacity','gain'])assert.ok(Math.abs(a[k]-b[k])<.0005,ease+' '+k+' '+ms+'ms '+a[k]+' / '+b[k])
    }
  }
})

test('[EDIT-05] 文稿删段同步收拢标记，锁定轨道位置不变，无效区域无副作用',()=>{
  const f=core.project('字幕剪辑')
  core.addMedia(f,stock())
  const sub=core.addText(f,{start:950,end:3100,text:'锁定字幕'})
  core.trackOf(f,sub).locked=true
  f.markers=[0,1000,1050,2400,3800].map(at=>({at,name:String(at)}))
  core.removeRange(f,1000,2400)
  assert.deepEqual(f.markers,[{at:0,name:'0'},{at:1000,name:'2400'},{at:2400,name:'3800'}])
  assert.equal(f.items.find(v=>v.id===sub.id).start,950)
  const before=structuredClone(f)
  assert.throws(()=>core.removeRange(f,1000,300),/范围/)
  assert.deepEqual(f,before)
})

test('[EDIT-04] 连续修剪越过原淡入时移除旧偏移，允许在新边界设置转场',()=>{
  const f=core.project('反复修剪'),a=stock(),v=core.addMedia(f,a)
  v.intro='fade';v.introMs=520;v.fadeIn=520
  core.trimEdge(f,v,'left',150,a.duration)
  core.validateFilm(f)
  core.trimEdge(f,v,'left',710,a.duration)
  core.validateFilm(f)
  assert.equal(v.intro,'cut')
  assert.equal(v.fadeIn,0)
  assert.equal(v.introAt,undefined)
  assert.equal(v.fadeInAt,undefined)
})
test('[EDIT-04] 关键帧达到上限时切分不额外添加恒值段端点',()=>{
  const f=core.project('密集关键帧'),v=core.addMedia(f,stock())
  for(let n=0;n<2048;n++)v.keys.push({...core.homePose(),x:n%100,at:n+1,ease:'linear'})
  core.validateFilm(f)
  checkSection(f,[3000])
})

test('[EDIT-04] 250 条固定种子时间线在任意切点与重新载入后保留源画面时间和关键帧',t=>{
  // Deterministic input exercises adjacent cuts, non-integral rates, sections
  // outside the keyed interval and mixed interpolation on the same clip.
  let seed=20261228,sections=0,points=0
  const random=()=>{
    seed=(Math.imul(1664525,seed)+1013904223)>>>0
    return seed/4294967296
  }
  for(let trial=0;trial<250;trial++){
    const duration=1300+Math.floor(random()*18000),a={...stock(),duration}
    const f=core.project('不同切点'),i=core.addMedia(f,a)
    i.speed=.125+1.75*random();i.endSpeed=2-i.speed
    i.reverse=trial%2===1
    for(let n=0;n<10;n++)core.putKey(i,Math.floor(random()*(duration+1)),{
      opacity:Math.round(random()*100),gain:Math.round(random()*400),x:Math.round(random()*600)-300
    },['hold','smooth','linear'][Math.floor(random()*3)])
    const original=structuredClone(i)
    for(let cut=0;cut<25;cut++){
      const at=1+Math.floor(random()*(duration-1))
      const src=f.items.find(v=>v.start<at&&at<core.endOf(v))
      if(src)assert.ok(core.split(f,src.id,at))
    }
    const saved=core.validateFilm(JSON.parse(JSON.stringify(f)))
    let expectedStart=0
    for(const item of saved.items){
      core.validateSource(item,a)
      assert.equal(item.start,expectedStart)
      expectedStart=core.endOf(item)
      sections++
      const d=item.length
      for(const dt of [0,1,Math.floor(d/4),Math.floor(d/2),Math.floor(.95*d),d-1,d]){
        const at=item.start+dt,where='第 '+(trial+1)+' 组，'+at+' ms'
        assert.ok(Math.abs(core.sourceTime(item,dt)-core.sourceTime(original,at))<.001,where)
        const p=core.tween(item,dt),q=core.tween(original,at)
        for(const key of ['x','gain','opacity'])assert.ok(Math.abs(p[key]-q[key])<.001,key+' '+where)
        points++
      }
    }
    assert.equal(expectedStart,duration)
  }
  t.diagnostic(sections+' 个区段，'+points+' 次时间与参数比对')
})
test('[SUB-01] SRT 保留台词里的箭头、比较式、反斜杠和换行，兼容单 CR 与无空行的连续字幕',()=>{
  const input='\uFEFF1\r00:00:01,125 --> 00:00:02,375\r入口 --> 出口\r2 < 3 且 5 > 4\r\r2\r00:00:02,500 --> 00:00:03,000\rC:\\New\r3\r00:00:03,000 --> 00:00:04,000\r结束'
  const rows=[{start:1125,end:2375,text:'入口 --> 出口\n2 < 3 且 5 > 4'},
    {start:2500,end:3000,text:'C:\\New'},{start:3000,end:4000,text:'结束'}]
  assert.deepEqual(core.parseSubtitles(input),rows)
  assert.deepEqual(core.parseSubtitles(input.replaceAll('\r','\r\n')),rows)
  for(const kind of ['srt','vtt']){
    const encoded=core.serializeCues(rows,kind)
    assert.deepEqual(core.parseSubtitles(encoded),rows)
    if(kind==='vtt')assert.equal(encoded.split('-->').length,rows.length+1)
  }
})
test('[SUB-01] WebVTT 仅取台词，忽略 NOTE 和定位标记，解码文本实体并保留字面标签',()=>{
  const doc='WEBVTT\n\nNOTE 注解\n00:00.100 --> 00:00.900\n说明文字\n\nabc\n00:01.000 --> 00:02.500 align:start position:20%\n<v 小夏><i>我 &amp; 你</i> &lt;b&gt; &#x4E2D;<br>第二行</v>'
  const cues=[{start:1000,end:2500,text:'我 & 你 <b> 中\n第二行'}]
  assert.deepEqual(core.parseSubtitles(doc),cues)
  for(const kind of ['srt','vtt'])assert.deepEqual(core.parseSubtitles(core.serializeCues(cues,kind)),cues)
})
test('[SUB-01] ASS 按事件字段读取逗号、多行和普通花括号，毫秒级选段至少导出一个厘秒',()=>{
  const doc='[Events]\nFormat: Marked, Start, End, Text\nDialogue: 0,0:00:00.12,0:00:01.22,{\\an8}第一行,内容\\N第二行 {变量}'
  const cues=[{start:120,end:1220,text:'第一行,内容\n第二行 {变量}'}]
  assert.deepEqual(core.parseSubtitles(doc),cues)
  assert.deepEqual(core.parseSubtitles(core.serializeCues(cues,'ass')),cues)
  for(const start of [0,1,9,31,495,86399999]){
    const rows=core.parseSubtitles(core.serializeCues([{start,end:start+1,text:'短'}],'ass'))
    assert.equal(rows.length,1)
    assert.ok(rows[0].start>=0&&rows[0].end<=86400000&&rows[0].end>rows[0].start)
    assert.ok(Math.abs(rows[0].start-start)<10)
  }
})
test('[SUB-01] 无效字幕时间、超长文本、未知格式不能写成看似成功的字幕文件',()=>{
  for(const [start,end] of [[1000,1000],[-1,1000],[NaN,600],[0,Infinity],[0,86400001],[1001,1000]]){
    assert.throws(()=>core.serializeCues([{start,end,text:'无效'}]),/字幕/)
  }
  assert.throws(()=>core.serializeCues([{start:0,end:1000,text:'字'.repeat(6001)}],'vtt'),/字幕/)
  assert.throws(()=>core.serializeCues([{start:0,end:1000,text:'字'}],'xyz'),/字幕/)
  assert.throws(()=>core.parseSubtitles('00:99:01,000 --> 00:99:02,000\n无效'),/字幕/)
})

test('字幕分组应用保护异类、旧工程未确认文字、锁轨及未选属性',()=>{
  const f=core.project('混排')
  const cue=(start,text)=>core.addText(f,{text,start,end:start+1000})
  const src=cue(0,'原句'),dest=cue(1000,'第二句'),title=cue(2000,'标题'),ordinary=cue(3000,'普通文字')
  const old=cue(4000,'旧句'),oldTitle=cue(0,'旧标题'),locked=cue(1000,'锁定'),other=cue(1000,'跨轨字幕')
  title.textRole='title';ordinary.textRole='text'
  delete old.textRole;delete oldTitle.textRole
  oldTitle.y=-28;oldTitle.style.size=6;oldTitle.style.box=48
  core.trackOf(f,locked).locked=true
  src.x=-25;src.style.size=7;src.style.color='#ffff00'
  const attrs=core.captureAttributes(f,src)
  const before=structuredClone(f)
  const selected=f.items.map(i=>i.id)
  const forScope=(scope,legacy=false)=>core.attributeTargets(f,src,selected,scope,attrs,legacy).map(i=>i.text)
  assert.deepEqual(forScope('current'),['原句'])
  assert.deepEqual(forScope('track'),['原句','第二句'])
  assert.deepEqual(forScope('selected'),['原句','第二句','跨轨字幕'])
  assert.deepEqual(forScope('selected',true),['原句','第二句','旧句','跨轨字幕'])
  core.applyAttributes(f,src.id,selected,'track',attrs,['font'])
  const after=structuredClone(before)
  after.items[1].style.size=7
  assert.deepEqual(f,after)
  core.putKey(dest,0,{x:1});core.putKey(dest,500,{x:11})
  core.applyAttributes(f,src.id,selected,'track',attrs,['paint','position'])
  assert.equal(dest.style.color,src.style.color)
  assert.deepEqual(dest.keys.map(k=>k.x),[-24,-14])
  assert.equal(other.style.size,5)
  assert.equal(dest.x,-25)
  assert.equal(dest.text,'第二句')
  assert.equal(dest.start,1000)
  assert.equal(dest.length,1000)
  assert.equal(old.style.size,5)
  src.style.color='#00ff00'
  assert.equal(attrs.style.color,'#ffff00')
  assert.equal(dest.style.color,'#ffff00')
})

test('素材选段按源文件与内容校验，四种添加路径共用源区间',()=>{
  const f=core.project('选段'),a={...stock(),audio:true,duration:8000}
  const r={sha:a.sha,from:4320,to:6320}
  for(const time of [undefined,3000,7000,10000]){
    const i=core.addFromBin(f,a,r,time)
    assert.deepEqual([i.offset,i.length,core.sourceTime(i,1960)],[4320,2000,6280])
  }
  const audio=core.addFromBin(f,a,r,1000,undefined,true)
  assert.deepEqual([audio.kind,audio.start,audio.offset,audio.length],['audio',1000,4320,2000])
  for(const old of [undefined,{...r,sha:'bad'},{...r,to:433},{...r,to:8001}]){
    const i=core.addFromBin(f,a,old)
    assert.deepEqual([i.offset,i.length],[0,8000])
  }
  core.validateFilm(f)
})
test('Q / W 仅修剪单个可编辑片段内部，保留空隙、倒放、速度和关键帧曲线',()=>{
  for(const reverse of [true,false])for(const edge of ['left','right']){
    const f=core.project('修剪'),i=core.addMedia(f,stock(),400)
    const rest=core.addMedia(f,stock(),5000)
    i.reverse=reverse
    core.retime(f,i,.25,1.75)
    core.putKey(i,0,{x:-20,scale:60},'smooth')
    core.putKey(i,3400,{x:35,scale:120},'linear')
    const initial=structuredClone(f)
    const before=structuredClone(i)
    for(const ids of [[],[i.id,rest.id],['absent']])assert.equal(core.trimAtCursor(f,ids,1800,edge),false)
    for(const at of [399,400,4600,4601,NaN])assert.equal(core.trimAtCursor(f,[i.id],at,edge),false)
    core.trackOf(f,i).locked=true
    assert.equal(core.trimAtCursor(f,[i.id],1800,edge),false)
    core.trackOf(f,i).locked=false
    assert.deepEqual(f,initial)
    assert.equal(core.trimAtCursor(f,[i.id],1800,edge),true)
    assert.deepEqual([i.start,core.endOf(i),rest.start],edge==='left'?[1800,4600,5000]:[400,1800,5000])
    for(let t=0;t<i.length;t+=40){
      const dt=i.start-before.start+t
      assert.ok(Math.abs(core.sourceTime(i,t)-core.sourceTime(before,dt))<.002)
      assert.ok(Math.abs(core.tween(i,t).x-core.tween(before,dt).x)<.002)
    }
    core.validateFilm(f)
  }
})

test('审片定位取区间内首帧，保留精确时间、已在区间内的帧和短于一帧的对象',()=>{
  const item={start:60080,length:800}
  assert.equal(core.reviewTime(item,60080,30),60100)
  assert.equal(core.reviewTime(item,60080,25),60080)
  assert.equal(core.reviewTime(item,60340,30),60340)
  assert.equal(core.reviewTime({...item,length:5},60080,30),60080)
  assert.equal(core.reviewTime(item,60000,30),60000)
  for(const fps of [23.976,25,29.97,30,50,60])for(let start=0;start<3300;start+=13){
    const t=core.reviewTime({start,length:80},start,fps)
    const frame=Math.floor((t+.500001)*fps/1000)
    assert.equal(frame,Math.max(0,Math.ceil(start*fps/1000-1e-7)))
  }
})

test('画布只命中当前图层的绘制区域，处理旋转、反转蒙版、锁定和擦除转场',()=>{
  const label={kind:'text',id:'a'},video={kind:'video',id:'b',mask:{type:'circle',cx:50,cy:50,w:50,h:50}}
  const full={axes:[0,0,1,0,0,1],clip:[0,1]}
  const hits=[{item:label,region:full},{item:video,region:{axes:[1,0,0,1,-1,0],clip:[0,.62]}}]
  assert.equal(core.pickPoint(hits,.5,.5),video)
  assert.equal(core.pickPoint(hits,.69,.5),label)
  assert.equal(core.pickPoint(hits,.1,.9),label)
  assert.equal(core.pickPoint(hits,1.4,.3),undefined)
  hits[1].locked=true
  assert.equal(core.pickPoint(hits,.5,.5),undefined)
  hits[1].locked=false
  video.mask.invert=true
  assert.equal(core.pickPoint(hits,.5,.5),label)
  assert.equal(core.pickPoint(hits,.2,.9),video)
  video.mask={type:'polygon',points:[[10,10],[10,90],[90,50]]}
  assert.equal(core.pickPoint(hits,.5,.5),video)
  assert.equal(core.pickPoint(hits,.2,.9),label)
  assert.ok(core.outline(hits[1].region).split(' ').every(pair=>+pair.split(',')[0]<=.620001))
  assert.equal(core.outline({axes:[.8,0,.2,0,0,.2],clip:[0,.6]}),'')
})
test('旧版、已替换或没有真实区间的助手动作不进入总览',()=>{
  const f=core.project('总览')
  const a={id:core.uid(),title:'片段',file:'test.mov',sha:'a'.repeat(64),duration:9000,width:640}
  const i=core.addMedia(f,a)
  const shot={clip:i.id,start:i.start,length:i.length,chosen:{asset:a.id,title:a.title},agentSelection:true}
  const p={revision:2,currentRevision:2,state:'review',session:'one',film:f.id,decisions:[shot]}
  assert.equal(core.overviewPins(f,2,p)[0].kind,'agent')
  assert.deepEqual(core.overviewPins(f,3,p),[])
  for(const change of [{length:0},{start:1},{chosen:{asset:'other'}},{agentSelection:false}]){
    assert.deepEqual(core.overviewPins(f,2,{...p,decisions:[{...shot,...change}]}),[])
  }
  assert.deepEqual(core.overviewPins(f,2,{...p,session:undefined}),[])
  assert.deepEqual(core.overviewPins(f,2,{...p,currentRevision:3}),[])
})
