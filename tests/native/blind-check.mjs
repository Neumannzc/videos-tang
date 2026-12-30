// Smoke-test a fresh local review form in a disposable browser context.
// No viewer response is retained or passed off as a human rating.
import assert from 'node:assert/strict'
import {readFile, mkdir, mkdtemp, rm} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import path from 'node:path'
import {pathToFileURL} from 'node:url'
import {spawnSync} from 'node:child_process'
import {chromium} from 'playwright'
const folder=path.resolve(process.argv[2]||'output/acceptance/'+JSON.parse(await readFile('package.json','utf8')).version+'/blind')
const file=path.join(folder,'index.html')
const html=await readFile(file,'utf8')
assert.doesNotMatch(html,/1\.\d+\.\d+|0\.10\.0|"picks"|"engine"/)
const errors=[]
const scratch=await mkdtemp(path.join(tmpdir(),'tang-blind-check-'))
const browser=await chromium.launch({executablePath:process.env.TANG_CHROMIUM})
try {
  const page=await browser.newPage({viewport:{width:1280,height:930},offline:true})
  page.on('pageerror',err=>errors.push(String(err)))
  await page.goto(pathToFileURL(file).href)
  const ready=()=>page.waitForFunction(()=>[...document.querySelectorAll('video')].every(v=>v.error || v.readyState>=2),{},{timeout:10000})
  const items={}
  for(let i=1;i<=5;i++){
    await ready()
    const clips=await page.locator('video').evaluateAll(v=>v.map(x=>[x.videoWidth,x.videoHeight,x.duration,x.error?.message??'']))
    assert.deepEqual(clips,[[540,540,8,''],[540,540,8,'']])
    assert(await page.locator('#download').isDisabled())
    assert.equal(await page.locator('#shots li').count(),4)
    if(i===1){
      await mkdir('tmp/pdfs',{recursive:true})
      await page.screenshot({path:'tmp/pdfs/blind.png',fullPage:true})
    }
    await page.click('#play')
    await page.waitForFunction(()=>[...document.querySelectorAll('video')].every(v=>v.currentTime>0.05),{},{timeout:4000})
    for(const [j,k] of ['A','B'].entries()){
      const key=i+k
      const row=items[key]={fit:(i+j)%5+1,pace:(i+j+1)%5+1}
      for(const [m,n] of Object.entries(row))await page.click('input[name="'+key+'-'+m+'"][value="'+n+'"] + span')
    }
    if(i===1){
      await page.reload()
      assert.equal(await page.locator('input:checked').count(),4)
    }
    if(i<5)await page.click('#next')
  }
  assert(await page.locator('#download').isEnabled())
  const [download]=await Promise.all([page.waitForEvent('download'),page.click('#download')])
  const answer=path.join(scratch,'temporary.json')
  await download.saveAs(answer)
  const values=JSON.parse(await readFile(answer,'utf8'))
  assert.deepEqual(values.items,items)
  const proc=spawnSync('python3',['tests/native/blind.py',folder,'--score',answer],{encoding:'utf8'})
  assert.equal(proc.status,0,proc.stderr)
  assert.equal(proc.stdout.trim().split('\n').length,2)
  await page.setViewportSize({width:375,height:780})
  await page.click('#pages button:first-child')
  assert(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  assert.deepEqual(errors,[])
  console.log(JSON.stringify({previews:10,fields:20,offline:true,download:true,validation:true,resume:true,mobile:true,humanScores:0}))
} finally {
  await browser.close()
  await rm(scratch,{recursive:true,force:true})
}
