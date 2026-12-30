// This is a disposable interaction test. It does not generate human evidence.
import assert from 'node:assert/strict'
import {readFile, writeFile, mkdtemp, rm, mkdir} from 'node:fs/promises'
import {tmpdir} from 'node:os'
import path from 'node:path'
import {pathToFileURL} from 'node:url'
import {spawnSync} from 'node:child_process'
import {chromium} from 'playwright'
const folder=path.resolve(process.argv[2]||'output/acceptance/'+JSON.parse(await readFile('package.json','utf8')).version+'/labels')
const file=path.join(folder,'index.html')
const html=await readFile(file,'utf8')
assert.doesNotMatch(html,/0\.10\.0|1\.\d+\.\d+|"recognized"|"reference"|"engine"/)
const scratch=await mkdtemp(path.join(tmpdir(),'tang-labels-test-'))
const browser=await chromium.launch({executablePath:process.env.TANG_CHROMIUM})
try {
  const page=await browser.newPage({viewport:{width:1300,height:960},offline:true})
  const errors=[]
  page.on('pageerror',e=>errors.push(e.message))
  await page.goto(pathToFileURL(file).href)
  await page.waitForFunction(()=>[...document.querySelectorAll('video,audio')].every(v=>v.readyState>=2))
  assert.equal(await page.locator('video').count(),20)
  await mkdir('tmp/pdfs',{recursive:true})
  await page.screenshot({path:'tmp/pdfs/annotate.png',fullPage:true})
  for(let i=1;i<=20;i++){
    assert(await page.isDisabled('#download'))
    if(i===1){
      await page.click('#none')
      await page.check('#unclear')
      await page.reload()
      assert(await page.isChecked('#unclear'))
      assert(await page.isDisabled('#transcript'))
      await page.locator('audio').evaluate(el=>el.play())
      await page.waitForFunction(()=>document.querySelector('audio').currentTime>0.08)
    }else{
      await page.locator('.tile').nth(i-1).click()
      await page.fill('#transcript','临时测试')
    }
    if(i<20)await page.click('#next')
  }
  const [download]=await Promise.all([page.waitForEvent('download'),page.click('#download')])
  const answer=path.join(scratch,'answers.json')
  await download.saveAs(answer)
  const run=spawnSync('python3',['tests/native/annotate.py',folder,'--score',answer],{encoding:'utf8'})
  assert.equal(run.status,0,run.stderr)
  for(const line of run.stdout.trim().split('\n')){
    const row=JSON.parse(line)
    assert.equal(row.noApplicableImage.length,1)
    assert.equal(row.unclearAudio.length,1)
    assert.equal(row.chars,19*4)
  }
  await page.setViewportSize({width:375,height:790})
  const swapped=JSON.parse(await readFile(answer,'utf8'))
  const first=swapped.items[1],last=swapped.items[20]
  const saved=first.audio
  first.audio=last.audio
  last.audio=saved
  const badFile=path.join(scratch,'mismatched.json')
  await writeFile(badFile,JSON.stringify(swapped))
  const invalid=spawnSync('python3',['tests/native/annotate.py',folder,'--score',badFile],{encoding:'utf8'})
  assert.notEqual(invalid.status,0)
  assert.match(invalid.stderr,/题目顺序不匹配/)
  assert(await page.evaluate(()=>document.body.scrollWidth<=innerWidth))
  assert.deepEqual(errors,[])
  console.log(JSON.stringify({previews:20,offline:true,audio:true,reload:true,export:true,scoreValidation:true,mobile:true,humanLabels:0}))
} finally {
  await browser.close()
  await rm(scratch,{recursive:true,force:true})
}
