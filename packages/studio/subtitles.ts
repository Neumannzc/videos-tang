import {formatTime,parseTime,type Cue} from './model'

const day=86400000
const timing=/^((?:\d{1,2}:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?)\s*-->\s*((?:\d{1,2}:)?\d{1,2}:\d{2}(?:[.,]\d{1,3})?)(?:\s+.*)?$/
function timestamp(raw:string){
  const value=raw.trim()
  if(!/^(?:\d{1,2}:)?[0-5]?\d:[0-5]\d(?:[.,]\d{1,3})?$/.test(value))return NaN
  return parseTime(value)
}
function valid(start:number,end:number){
  return Number.isSafeInteger(start)&&Number.isSafeInteger(end)&&end>start&&start>=0&&end<=day
}
const entities:Record<string,string>={amp:'&',lt:'<',gt:'>',quot:'"',apos:"'",nbsp:'\u00a0',lrm:'\u200e',rlm:'\u200f'}
function plain(text:string){
  return text.replace(/<br\s*\/?>/gi,'\n')
    .replace(/<\/?(?:b|i|u|s|font|v|c|ruby|rt|lang)(?:[.\s][^>\n]*)?>|<(?:\d{2}:)?\d{2}:\d{2}\.\d{3}>/gi,'')
    .replace(/&(amp|lt|gt|quot|apos|nbsp|lrm|rlm|#\d{1,7}|#x[\da-fA-F]{1,6});/g,(original,key:string)=>{
      if(key in entities)return entities[key]
      const n=Number(key.slice(1).replace(/^x/,'0x'))
      return n>0&&n<=0x10ffff&&(n<0xd800||n>0xdfff)?String.fromCodePoint(n):original
    })
}
const escape=(s:string)=>s.replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;')
export function parseSubtitles(text:string):Cue[]{
  const rows=text.replace(/^\uFEFF/,'').split(/\r\n?|\n/),out:Cue[]=[]
  const vtt=/^WEBVTT(?:\s|$)/.test(rows[0])
  const add=(start:number,end:number,text:string)=>{
    text=text.trim()
    if(!text||!valid(start,end))return
    if(out.length>=5000||text.length>6000)throw Error('字幕文件过大，请分段导入。')
    out.push({start,end,text})
  }
  let fields=['layer','start','end','style','name','marginl','marginr','marginv','effect','text']
  for(let n=0;n<rows.length;n++){
    const s=rows[n].trim()
    if(vtt&&/^(?:NOTE|STYLE|REGION|WEBVTT)(?:\s|$)/.test(s)){
      while(n+1<rows.length&&rows[n+1].trim())n++
      continue
    }
    if(/^format:/i.test(s)&&/start/i.test(s))fields=s.slice(7).split(',').map(k=>k.trim().toLowerCase())
    if(/^dialogue:/i.test(s)){
      const items=s.slice(9).split(',')
      const index=fields.indexOf('text')
      if(index===-1||!items[fields.indexOf('start')]||!items[fields.indexOf('end')])continue
      add(timestamp(items[fields.indexOf('start')]),timestamp(items[fields.indexOf('end')]),
        items.slice(index).join(',').replace(/\{\\[^}]+\}/g,'').replace(/\\[Nn]/g,'\n').replace(/\\h/g,'\u00a0'))
    }else{
      const m=timing.exec(s)
      if(!m)continue
      const lines:string[]=[]
      while(n+1<rows.length&&rows[n+1].trim()){
        const line=rows[n+1].trim()
        if(timing.test(line)||lines.length&&/^\d+$/.test(line)&&timing.test(rows[n+2]?.trim()||''))break
        lines.push(rows[++n])
      }
      add(timestamp(m[1]),timestamp(m[2]),plain(lines.join('\n')))
    }
  }
  if(!out.length)throw Error('没有识别到有效的 SRT、VTT 或 ASS 字幕。')
  return out.sort((a,b)=>a.start-b.start)
}
export function serializeCues(cues:Cue[],format:'srt'|'ass'|'vtt'='srt'){
  if(!['srt','vtt','ass'].includes(format)||!Array.isArray(cues)||
      cues.some(c=>!c||!valid(c.start,c.end)||typeof c.text!=='string'||c.text.length>6000||c.text.includes('\0'))){
    throw Error('字幕格式、文本或起止时间无效。')
  }
  const sorted=cues.filter(c=>c.text.trim()).sort((a,b)=>a.start-b.start)
  if(!sorted.length)throw Error('没有可导出的字幕。')
  if(format==='ass'){
    const time=(n:number)=>formatTime(n).slice(0,-1).replace(/^0/,'')
    const dialogue=(c:Cue)=>{
      const start=Math.min(day-10,Math.round(c.start/10)*10)
      const end=Math.max(start+10,Math.round(c.end/10)*10)
      const body=c.text.replace(/\{\\[^}]+\}/g,'').replace(/\r\n?|\n/g,'\\N')
      return 'Dialogue: 0,'+time(start)+','+time(end)+',Default,,0,0,0,,'+body+'\n'
    }
    return '[Script Info]\nScriptType: v4.00+\nPlayResX: 1920\nPlayResY: 1080\n[V4+ Styles]\n'+
      'Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n'+
      'Style: Default,Noto Sans CJK SC,56,&H00FFFFFF,&H0000FFFF,&H00101010,&H80000000,0,0,0,0,100,100,0,0,1,3,1,2,60,60,90,1\n'+
      '[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n'+
      sorted.map(dialogue).join('')
  }
  const time=(v:number)=>formatTime(v).replace('.',format==='srt'?',':'.')
  return (format==='vtt'?'WEBVTT\n\n':'')+sorted.map((c,n)=>(n+1)+'\n'+time(c.start)+' --> '+time(c.end)+'\n'+escape(c.text.trim().replace(/\r\n?/g,'\n'))+'\n\n').join('')
}
