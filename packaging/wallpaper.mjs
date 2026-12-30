// Original vector illustration "余晖". Deterministic ridgelines, pine silhouettes and water.
import {writeFileSync} from 'node:fs'
let seed=439923
const random=()=>((seed=Math.imul(seed,1664525)+1013904223>>>0)/4294967296)
const round=x=>Math.round(x*10)/10
const gradient=(id,...colors)=>`<linearGradient id="${id}" x2="0" y2="1">${colors.map((color,i)=>`<stop offset="${i/(colors.length-1)}" stop-color="${color}"/>`).join('')}</linearGradient>`
const result=[`<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 1920 1200" preserveAspectRatio="xMidYMid slice">
<defs>
${gradient('sky','#4a96c3','#8ac8da','#f6d7b1','#ffd298')}
${gradient('water','#fce0ae','#65adba','#277b94','#114d66','#123d54')}
${gradient('ridge','#6289a1','#94b9c2')}
${gradient('river','#558aa0','#5aa0ab')}
${gradient('hill','#28647d','#377e8d')}
${gradient('green','#143f56','#276575')}
${gradient('front','#113b50','#0a273a')}
<radialGradient id="glow"><stop stop-color="#fffad0"/><stop offset=".36" stop-color="#ffe1a3" stop-opacity=".78"/><stop offset="1" stop-color="#ffd395" stop-opacity="0"/></radialGradient>
<radialGradient id="sunset"><stop stop-color="#ffd9a1" stop-opacity=".9"/><stop offset="1" stop-color="#f5c292" stop-opacity="0"/></radialGradient>
<path id="pine" d="M0 0L-4 20L-2 19L-8 32L-4 31L-10 44L-6 43L-14 59L-8 56L-15 72L-8 70L-18 88L-10 87L-17 96L-2 94L-2 104L2 104L2 95L17 97L10 85L18 87L9 69L14 70L7 54L12 57L6 41L10 44L4 30L7 32L2 18L4 20Z"/>
<path id="bird" d="M-16 -5Q-4 -4 0 0Q3 -7 15 -8Q6 -7 0 5Q-6 -2 -16 -5Z"/>
</defs>
<rect width="1920" height="735" fill="url(#sky)"/>
<ellipse cx="1425" cy="460" rx="890" ry="646" fill="url(#glow)"/>
<circle cx="1433" cy="453" r="106" fill="#fff8cf"/>
<g fill="#fff8da" opacity=".54">
<path d="M-120 253Q-29 239 83 241Q144 202 219 230Q304 218 362 255L500 266L-20 270Z"/>
<path d="M721 335Q800 330 816 319Q866 301 914 312Q947 274 1006 300Q1073 281 1132 317Q1189 309 1272 341Z"/>
<path d="M1523 217Q1590 211 1603 200Q1642 192 1683 202Q1724 163 1781 174Q1820 137 1884 154Q1933 139 1982 147V214Z"/>
<path d="M145 291Q380 277 565 292ZM1404 248Q1678 234 1832 244ZM1594 335Q1778 322 1834 334ZM525 208Q652 194 704 208Z"/></g>
<g fill="#345e74"><use xlink:href="#bird" transform="translate(1265 327) scale(1.2)"/><use xlink:href="#bird" transform="translate(1210 303) scale(.72)"/><use xlink:href="#bird" transform="translate(1297 284) scale(.64)"/></g>`]
const add=s=>result.push(s)
const makePath=points=>'M'+points.map(p=>p.map(round).join(' ')).join('L')
function split(a,b,rough){
  if(Math.abs(b[0]-a[0])<9)return [a]
  const m=[(a[0]+b[0])/2,(a[1]+b[1])/2+rough*(random()-.5)]
  return split(a,m,rough*.63).concat(split(m,b,rough*.63))
}
function mountain(points,color,end=736,rough=20,tree=0){
  const edge=points.slice(1).flatMap((b,i)=>split(points[i],b,rough)).concat([points.at(-1)])
  const d=makePath(edge)
  add(`<path d="${d}L${points.at(-1)[0]} ${end}H${points[0][0]}Z" fill="url(#${color})"/>`)
  if(tree){
    for(const [x,y] of edge){
      const size=(.25+random()*.82)*tree
      add(`<use xlink:href="#pine" fill="${color==='front'?'#10384c':'#1b5265'}" transform="translate(${round(x)} ${round(y-size*85)}) scale(${size.toFixed(2)})"/>`)
    }
  }
}
mountain([[0,465],[134,392],[193,427],[340,345],[459,424],[504,405],[802,562],[974,476],[1051,517],[1119,486],[1306,581],[1420,557],[1548,501],[1624,424],[1664,448],[1770,340],[1827,375],[1920,302]],'ridge')
add(`<g fill="#e4e5d8"><path d="M249 396L340 345L443 412L384 389L353 384L331 366L322 393L306 382Z"/><path d="M1698 411L1770 340L1827 375L1920 302V345L1883 338L1850 382L1825 382L1782 366L1767 382L1752 378Z"/></g>`)
mountain([[0,339],[139,456],[167,444],[421,557],[593,505],[771,592],[895,564],[1045,631],[1137,573],[1350,633],[1532,552],[1613,573],[1770,468],[1920,421]],'river',740,16)
mountain([[0,460],[93,490],[220,565],[310,549],[525,633],[615,621],[882,700],[1120,639],[1278,681],[1559,611],[1694,595],[1920,469]],'hill',738,14)
add(`<rect y="710" width="1920" height="490" fill="url(#water)"/><ellipse cx="1400" cy="742" rx="488" ry="321" fill="url(#sunset)"/>`)
for(let i=0;i<310;i++){
  const y=random()**1.6,x=random()*1920
  add(`<path d="M${Math.round(x)} ${Math.round(715+y*480)}h${Math.round(8+random()**2*100)}" stroke="${random()<.35?'#125871':'#ffffda'}" opacity=".22" stroke-width="${round(1+y*1.3)}"/>`)
}
for(let i=0;i<72;i++){
  const y=random()**1.4
  add(`<path d="M${Math.round(1433+(random()-.6)*(135+320*y))} ${Math.round(713+y*285)}h${Math.round(10+random()*108)}" stroke="#fff6c6" opacity="${round(.95-y*.78)}" stroke-width="2"/>`)
}
mountain([[0,492],[115,575],[300,613],[428,661],[655,705],[800,721],[866,744]],'green',746,8,.22)
mountain([[1287,736],[1380,703],[1536,682],[1679,630],[1748,623],[1920,538]],'green',739,10,.16)
mountain([[0,642],[219,735],[325,736],[539,799],[626,816]],'green',817,12,.31)
mountain([[1518,804],[1617,771],[1729,753],[1920,670]],'green',806,8,.28)
add(`<g transform="translate(1190 865)"><ellipse cy="7" rx="58" ry="3" fill="#134156" opacity=".5"/><path d="M-47 -6L43 -7L30 4H-30Z" fill="#26384b"/><path d="M-2 -94V-5" stroke="#34434b" stroke-width="2"/><path d="M-7 -89L-40 -13H-7Z" fill="#ffe7bf"/><path d="M2 -72L35 -14H2Z" fill="#ed795b"/><path d="M-7 18L-32 14H-7V45L-3 34Z" fill="#fff7ce" opacity=".38"/></g>`)
mountain([[-16,655],[85,802],[182,850],[335,955],[450,996],[590,1079],[863,1164],[1000,1211]],'front',1240,9,1.04)
mountain([[1017,1212],[1293,1158],[1453,1101],[1608,1003],[1746,962],[1936,783]],'front',1250,11,1.18)
for(const side of [0,1920]){
  for(let i=0;i<45;i++){
    const x=random()*535,y=side===0?760+x*.77:900+x*.5,sz=1.3+random()*2.1
    const h=y+random()*120
    add(`<use xlink:href="#pine" fill="#0a293d" transform="translate(${round(Math.abs(side-x))} ${round(h)}) scale(${sz.toFixed(2)})"/>`)
  }
}
add('</svg>')
writeFileSync('apps/desktop/assets/wallpaper.svg',result.join('\n'))
