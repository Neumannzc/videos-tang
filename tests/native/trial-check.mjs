// Standalone trial log. No real data, no physical device, no network access.
import {chromium} from 'playwright'
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {existsSync} from 'node:fs'
import {copyFile,mkdir,mkdtemp,readFile,rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import path from 'node:path'
import {pathToFileURL} from 'node:url'

const version=JSON.parse(await readFile('package.json','utf8')).version
const src=path.resolve('output/review',version,'试剪记录.html')
const folder=await mkdtemp(path.join(tmpdir(),'tang-forms-'))
const sample=path.join(folder,'offline.html')
const shots=process.env.TANG_REPORT_SCREENSHOTS
const widths=[1366,1024,768,390,320]
const errors=[]
const browser=await chromium.launch({executablePath:process.env.TANG_CHROMIUM||
  ['/usr/bin/google-chrome','/usr/bin/chromium'].find(existsSync)})
try{
  await copyFile(src,sample)
  const screen=await browser.newPage({viewport:{width:1366,height:928},offline:true,acceptDownloads:true,reducedMotion:'reduce'})
  screen.setDefaultTimeout(5000)
  screen.on('pageerror',error=>errors.push(error.message))
  screen.on('console',msg=>{if(msg.type()==='error')errors.push(msg.text().slice(0,240))})
  screen.on('request',req=>{if(!/^(file|blob|data):/.test(req.url()))errors.push('unexpected network request')})
  const show=async suffix=>{
    for(const width of widths){
      await screen.setViewportSize({width,height:928})
      const overflow=await screen.evaluate(()=>[...document.querySelectorAll('html,header,main,.stat,.split,.sheet,details[open],.head,.trio,section,.tip,.item,.tools,label,.cmd')]
        .filter(el=>el.clientWidth&&el.scrollWidth>el.clientWidth+2).map(el=>el.className||el.id||el.tagName))
      assert.deepEqual(overflow,[],String(width)+' '+suffix+' '+JSON.stringify(overflow))
      if(shots&&[1366,390].includes(width)){
        await mkdir(shots,{recursive:true})
        await screen.screenshot({path:path.join(shots,suffix+'-'+width+'.png'),fullPage:true})
      }
    }
    await screen.setViewportSize({width:1366,height:928})
  }
  const find=id=>screen.locator('#'+id)
  const click=async id=>find(id).click()
  const content=async id=>(await find(id).textContent()).trim()
  const fill=async values=>{for(const [key,v] of Object.entries(values))await find(key).fill(String(v))}
  const approve=()=>screen.once('dialog',d=>d.accept())
  const download=async id=>{
    const [d]=await Promise.all([screen.waitForEvent('download'),click(id)])
    return readFile(await d.path(),'utf8')
  }
  const restore=async data=>find('file').setInputFiles({name:'sample.json',mimeType:'application/json',buffer:Buffer.from(data)})
  await screen.goto(pathToFileURL(sample).href)
  await screen.waitForSelector('.empty')
  await show('empty')
  assert.ok((await content('count')).startsWith('0 '))
  assert.ok(await find('csv').isDisabled())
  await click('save')
  assert.match(await content('status'),/至少填写/)
  await fill({speech:120})
  await click('save')
  assert.match(await content('status'),/两个数/)
  await click('timer')
  await screen.waitForFunction(()=>parseFloat(document.querySelector('#proof').value)>.12)
  assert.equal(await find('proof').getAttribute('readonly'),'')
  await click('timer')
  const seconds=Number(await find('proof').inputValue())
  await click('timer')
  await screen.waitForFunction(n=>parseFloat(document.querySelector('#proof').value)>n,seconds)
  await click('timer')
  assert.ok(Number(await find('proof').inputValue())>seconds)
  await fill({proof:72.5,shots:8,kept:10,edits:2})
  await click('save')
  assert.match(await content('status'),/不能超过/)
  await fill({kept:6})
  await screen.click('#quality summary')
  await fill({pauses:10,clipped:1,flags:7,actionable:3,offsets:0,restore:15})
  await screen.click('#play summary')
  const [demo]=await Promise.all([screen.waitForEvent('download'),click('probe')])
  const fixture=createHash('sha256').update(await readFile(await demo.path())).digest('hex')
  assert.equal(fixture,'20bf28d02f945ddbe2f0ebf10475f834a94fc75acc2c596ccb64177c741f5544')
  await fill({frame:100})
  await click('save')
  assert.match(await content('status'),/输出设备/)
  await find('device').selectOption({label:'有线音箱或耳机'})
  await fill({moving:150,sound:125.5})
  await click('save')
  assert.equal(await content('seconds'),'36.3秒')
  assert.equal(await content('ratio'),'75%')
  assert.equal(await content('mean'),'2次')
  await find('kind').selectOption({label:'多人采访'})
  await fill({proof:17.5,speech:60,shots:2,kept:1,edits:0})
  await click('save')
  await fill({edits:4})
  await click('save')
  assert.equal(await content('count'),'3 条')
  assert.equal(await content('seconds'),'30秒')
  assert.equal(await content('ratio'),'70%')
  assert.equal(await content('mean'),'2次')
  assert.match(await content('extra'),/10%/)
  assert.match(await content('extra'),/42.9%/)
  await screen.reload()
  await screen.waitForSelector('#rows article')
  assert.equal(await content('count'),'3 条')
  await screen.click('[aria-label="编辑记录 #001"]')
  assert.equal(await find('sound').inputValue(),'125.5')
  await show('filled')
  await fill({edits:5})
  await click('save')
  assert.equal(await content('mean'),'3次')
  assert.equal(await content('count'),'3 条')
  const file=await download('backup')
  const csv=await download('csv')
  const lines=csv.trim().split(/\r?\n/)
  assert.equal(lines.length,4)
  assert.ok(lines.every(l=>l.split(',').length===19))
  assert.match(lines[1],/有线音箱或耳机/)
  assert.match(lines[2],/多人采访/)
  assert.match(lines[3],/"4"/)
  assert.equal(JSON.parse(file).rows[2].speech,null)
  const invalid=JSON.parse(file)
  invalid.rows[0].shots=1
  await restore(JSON.stringify(invalid))
  await screen.waitForFunction(()=>document.querySelector('#status').textContent.includes('未恢复'))
  assert.equal(await content('count'),'3 条')
  approve()
  await screen.click('[aria-label="删除记录 #001"]')
  assert.equal(await content('count'),'2 条')
  assert.equal(await content('ratio'),'50%')
  approve()
  await restore(file)
  await screen.waitForFunction(()=>document.querySelector('#count').textContent==='3 条')
  assert.equal(await download('backup'),file)
  assert.equal(await download('csv'),csv)
  await screen.setViewportSize({width:320,height:700})
  await fill({edits:0})
  await click('save')
  assert.equal(await content('count'),'4 条')
  assert.equal(await content('mean'),'2.3次')
  await screen.reload()
  assert.equal(await content('count'),'4 条')
  assert.deepEqual(errors,[])
  console.log(JSON.stringify({version,sha256:createHash('sha256').update(await readFile(sample)).digest('hex'),
    fixture,widths,offline:true,validation:true,pauseResume:true,weighted:true,omitMissing:true,countZero:true,
    reload:true,edit:true,delete:true,backup:true,csv:true,restore:true,humanRecords:0}))
}finally{
  await browser.close()
  await rm(folder,{recursive:true,force:true})
}
