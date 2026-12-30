// Inline the same theme-aware SVG for local files and the management page.
document.querySelector('.illustration').innerHTML = `
     <svg viewBox="0 0 720 320" preserveAspectRatio="xMaxYMid slice" fill="none">
      <defs>
        <linearGradient id="sky" x2="0" y2="1">
          <stop stop-color="var(--sky-high)"/><stop offset=".63" stop-color="var(--sky-low)"/><stop offset="1" stop-color="var(--lake)"/>
        </linearGradient>
        <radialGradient id="haze">
          <stop stop-color="var(--halo)" stop-opacity=".92"/><stop offset="1" stop-color="var(--halo)" stop-opacity="0"/>
        </radialGradient>
        <linearGradient id="petal" x2=".3" y2="1"><stop stop-color="#ffe3d6"/><stop offset=".45" stop-color="#ffa5af"/><stop offset="1" stop-color="#d83358"/></linearGradient>
        <linearGradient id="rose" x2=".5" y2="1"><stop stop-color="#ffb197"/><stop offset=".6" stop-color="#f45870"/><stop offset="1" stop-color="#aa2448"/></linearGradient>
        <linearGradient id="leaf" x2=".9" y2=".5"><stop stop-color="#273d43"/><stop offset="1" stop-color="#518071"/></linearGradient>
        <path id="petal1" d="M0 1C-6-1-13-12-9-18Q-7-22-2-20L0-18Q5-23 9-19C15-14 8-3 0 1Z"/>
        <g id="five">
          <use href="#petal1"/><use href="#petal1" transform="rotate(72)"/><use href="#petal1" transform="rotate(144)"/><use href="#petal1" transform="rotate(216)"/><use href="#petal1" transform="rotate(288)"/>
          <g stroke="#ffe8b6" stroke-width=".65" stroke-linecap="round"><path d="M-3-9 0 0 6-7M-8-4 0 0 10 2M-6 6 0 0 2 9M-2 7 0 0 2-10M-8 2 0 0 7-2"/></g>
          <path d="M-3-9h.1M6-7h.1M-8-4h.1M10 2h.1M-6 6h.1M2 9h.1M-2 7h.1M2-10h.1M-8 2h.1M7-2h.1" stroke="#ffdfa1" stroke-linecap="round" stroke-width="2.3"/>
          <circle r="2.5" fill="#e25651"/>
        </g>
        <use id="bloom" href="#five" fill="url(#petal)"/>
        <use id="red" href="#five" fill="url(#rose)"/>
        <g id="bud">
          <path d="M0 0Q-5-12 4-21" stroke="#582c37" stroke-width="1.5"/>
          <path d="M1-10C-9-17-2-31 8-28 16-25 12-13 1-10" fill="url(#rose)"/>
          <path d="M1-9Q-6-14-5-21L2-14 9-16Z" fill="#703240"/>
        </g>
        <g id="leaves">
          <path d="M0 0Q-7-21-34-24-25-1 0 0M0 1Q-26 15-43 2-20-10 0 1" fill="url(#leaf)"/>
          <path d="M0 1-24-17M0 1-31 2" stroke="#abc497" opacity=".42"/>
        </g>
        <g id="spray">
          <use href="#leaves" transform="rotate(-25) scale(.9)"/>
          <use href="#leaves" transform="rotate(142) scale(.8)"/>
          <use href="#bud" transform="translate(-10 -2) rotate(-34) scale(1.1)"/>
          <use href="#red" transform="translate(-15 7) rotate(-22) scale(.82)"/>
          <use href="#bloom" transform="translate(14 -10) rotate(35) scale(.85)"/>
          <use href="#bloom" transform="translate(8 14) rotate(20)"/>
        </g>
        <g id="pine" fill="currentColor">
          <path d="M0-45q-3 8-7 11l5-1q-4 7-10 10l8-1q-4 6-12 10l10-1Q-8-12-18-7L-4-9-2 0H2L4-9l14 2Q8-12 6-17l10 1q-8-4-12-10l8 1q-6-3-10-10l5 1Q3-37 0-45"/>
        </g>
        <g id="grove">
          <use href="#pine" transform="scale(.7 .8)"/><use href="#pine" x="19"/><use href="#pine" transform="translate(34 0) scale(.6 .75)"/><use href="#pine" transform="translate(50 0) scale(.9 1.2)"/><use href="#pine" transform="translate(72 0) scale(.7)"/>
        </g>
        <g id="roof" fill="currentColor">
          <path d="m0-12 5 3Q25 1 36-6L31 1Q24 4 17 4L17 12H-17V4Q-24 4-31 1L-36-6Q-25 1-5-9Z"/>
          <path d="M-11 5v5m6-5v5M5 5v5m6-5v5" stroke="#ffd8a4" stroke-width="1.8"/>
        </g>
        <path id="bird" d="M0 0Q8-2 13 3Q17-5 28-7 17-3 14 7 8 2 0 0" fill="currentColor"/>
      </defs>
      <path fill="url(#sky)" d="M0 0h720v320H0z"/>
      <ellipse cx="332" cy="122" rx="235" ry="154" fill="url(#haze)"/>
      <circle class="sun" cx="331" cy="121" r="51" fill="var(--sun)"/>
      <path d="M57 101q70-2 120-8 6-2 12-1l-25 5 13 2 99 1-18 4H90ZM393 74l62-6 71 1-43 2 10 1-10 2H393ZM246 135l59-6 9 1-21 4 43 2-80 1Z" fill="var(--cloud)" opacity=".55"/>
      <g class="stars" fill="#fff8dd">
        <circle cx="144" cy="72" r="1.3"/><circle cx="279" cy="32" r="1.1"/><circle cx="482" cy="98" r="1.3"/><circle cx="245" cy="83" r=".9"/><circle cx="425" cy="47" r=".8"/><circle cx="339" cy="38" r=".9"/>
        <path d="m208 41 1.1 4 4 1-4 1-1.1 4-1-4-4-1 4-1ZM458 121l1 3 3 1-3 1-1 3-1-3-3-1 3-1Z"/>
      </g>
      <path fill="var(--far)" d="M0 109q66 18 103 27l23-1 20 8 13-2 45 19 24-4 26 5 32-13 15 3 24 15 28-4 49-22 20 3 36-16 50 9 66-36 66 12 80-6v114H0Z"/>
      <path fill="var(--mid)" d="M0 142l80-1 52 14 35-3 57 24 28 1 33 11 69-9 25-8 12 1 63-22 22-1 14-6 9 3 67-16 20 1 51 19 83-42v114H0Z"/>
      <path fill="var(--near)" d="m0 141 56-9 59 27 16-1 62 26 22 1 87 29 33 6H0Zm295 75 89-19 19-7 30 1 18-6 34-4 27-10 44-9 33-15 15-2 36-11 80 8v78H295Z"/>
      <path d="M0 212H720V320H0Z" fill="var(--lake)"/>
      <path d="M0 212h272l-56 4 27 3-64 8-61 22L0 251Zm407 0h313v90l-165-41-50-18-93-11 89-8-65-3 29-4Z" fill="var(--mid)" opacity=".42"/>
      <g fill="var(--glint)">
       <path d="M220 213h172l-15 2h-94zm55 6h79l-2 2h-32zm11 9 63-2 20 2-78 1zm-39 14 56-2 20 2-67 2zm61-7h48v1h-48zm20 15 60 1-6 1h-65zm-48 12 42-2 9 2-41 1zm-43 17 95-1 19 2zm20-29 13-1 13 1-16 1zm56 44 95-1 14 2-92 1z"/>
       <path d="M225 227h31m-88 11h59m165-8h36m-50 6h11m17 11h93m-211 9h20m45 18h29m-178-13h51m82 45h55m-166-4h75" stroke="var(--glint)" stroke-width="1.2" stroke-linecap="round"/>
      </g>
      <g color="var(--shore)">
        <path d="M473 210q40-13 89-35l40-3 15-6 46 15 57-25v67l-94-6-112-2-39-2-53-1Z" fill="currentColor"/>
        <use href="#grove" transform="translate(503 204) rotate(-12) scale(.6)"/>
        <use href="#grove" transform="translate(555 187) scale(.47)"/>
        <use href="#grove" transform="translate(622 193) scale(.84)"/>
        <g transform="translate(586 173) scale(.84)">
          <path d="M-19 0v7h38V0L0-57Z" fill="currentColor"/>
          <path d="M0-56v-32M-2-76h4M-2-71h4" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>
          <use href="#roof" y="-10"/><use href="#roof" transform="translate(0 -25) scale(.9)"/><use href="#roof" transform="translate(0 -39) scale(.79)"/><use href="#roof" transform="translate(0 -51) scale(.68)"/><use href="#roof" transform="translate(0 -62) scale(.61)"/>
        </g>
        <g class="birds"><use href="#bird" transform="translate(210 115) rotate(-9) scale(.84)"/><use href="#bird" transform="translate(240 127) rotate(12) scale(.53)"/><use href="#bird" transform="translate(191 134) scale(.44)"/></g>
        <g class="boat"><path d="M356 259q34 4 71-3-4 7-13 9h-46Z" fill="currentColor"/>
        <path d="M382 261q2-15 8-15h10q6 0 9 14Zm-9-13 3-3 3 3 2 12h-10Z" fill="currentColor"/>
        <path d="M386 258q0-8 5-10m-1 10q0-8 5-10" stroke="var(--glint)" opacity=".5"/>
        <circle cx="376" cy="243" r="2.6" fill="currentColor"/>
        <path d="m370 249 24 22" stroke="currentColor" stroke-width="1.5"/>
        <path d="m357 268 59 1-18 2Zm31 6 40-1-8 2Z" fill="currentColor" opacity=".55"/></g>
      </g>
      <path d="M392 320c99-10 139-46 193-53s97-52 135-42v95Z" fill="var(--shore)"/>
      <g color="var(--foreground)">
        <path d="M479 320q124-26 155-60l86-40v100Z" fill="currentColor"/>
        <use href="#grove" transform="translate(588 290) rotate(-17) scale(.6)"/>
        <use href="#grove" transform="translate(645 274) rotate(-15) scale(1.1)"/>
        <path d="M728 19c-66 35-94 18-122 21-42 4-65 19-105 7-26-8-41-12-76-5l52-4q30 12 50 14l-48 19 27-5 40-14 58-5c44 19 80 23 118 16Zm-92 29-71-31-25 2 30-8 49 23 14-3 35 6ZM704 32l-19 46-21 15-29 3 36 2 30-23 21-6Z" fill="currentColor"/>
        <path d="M420 57q47-24 88-9m-9 7q28-8 67-41m91 33q-21 8-37 27m-86-21q-33 20-51 39m174 4-28 15" stroke="currentColor" stroke-width="2" stroke-linecap="round"/>
      </g>
      <g>
        <use href="#spray" transform="translate(686 41) rotate(-13) scale(1.59)"/>
        <use href="#bloom" transform="translate(712 89) rotate(-30) scale(1.2)"/>
        <use href="#spray" transform="translate(617 34) rotate(10) scale(1.15)"/>
        <use href="#red" transform="translate(589 50) scale(.9)"/>
        <use href="#leaves" transform="translate(581 31) rotate(44) scale(1.5)"/>
        <use href="#spray" transform="translate(537 48) rotate(8) scale(.72)"/>
        <use href="#bloom" transform="translate(559 17) scale(.76)"/>
        <use href="#bud" transform="translate(537 39) rotate(-30) scale(.78)"/>
        <use href="#red" transform="translate(476 44) rotate(-6) scale(.6)"/>
        <use href="#bloom" transform="translate(450 48) rotate(10) scale(.51)"/>
        <use href="#bud" transform="translate(436 53) rotate(-78) scale(.65)"/>
        <use href="#leaves" transform="translate(511 63) rotate(-38) scale(.64)"/>
        <use href="#bloom" transform="translate(500 78) rotate(20) scale(.62)"/>
        <use href="#bud" transform="translate(492 83) rotate(-114) scale(.55)"/>
        <use href="#leaves" transform="translate(673 92) rotate(-72) scale(1.1)"/>
        <use href="#spray" transform="translate(663 89) rotate(33) scale(.82)"/>
        <use href="#bloom" transform="translate(629 106) rotate(-18) scale(.55)"/>
        <use href="#spray" transform="translate(695 295) rotate(-29) scale(1.8)"/>
        <use href="#spray" transform="translate(592 318) rotate(15) scale(1.15)"/>
        <use href="#red" transform="translate(638 305) rotate(-35) scale(1.2)"/>
        <use href="#leaves" transform="translate(574 313) rotate(30) scale(.94)"/>
      </g>
      <g fill="#f58398">
        <path id="fall" d="M0 0Q1 9 12 7 10-2 0 0" transform="translate(410 89) rotate(27)"/>
        <path d="M549 110q-7-12-13-2 6 7 13 2m-107 55q9-1 7-9-10 0-7 9M311 196q-9-4-10 0 5 6 10 0m-39 94q17 3 23-4-13-4-23 4m171-16q6 4 15-1-6-5-15 1m-40-36q7 2 12-3-6-3-12 3M185 49q8 9 14 4-5-9-14-4m408 187q-4-8-11-4 3 6 11 4M127 242q10 0 16-7-12-3-16 7"/>
      </g>
     </svg>
`;
