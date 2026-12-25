// Draws Grove's icon and writes every file made from it: grove.svg beside this script, the Mac app's icon and menu bar
// image in app/Resources, the reader's favicon and logo, and the icons a phone's home screen shows for the pages. The tree is a set of straight vectors whose arrowheads join into
// small crowns; below 128 pixels it blurs, so each smaller size has a simpler drawing.
//
// Usage: node packaging/icon/icon.mjs (on a Mac with Chrome, after `npm ci` at the root)
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from '@playwright/test'

const COLOURS = { trunk: '#fffaec', branch: '#feeec4', leaf: '#fbbf24' }

// A tree stands on [0,0] and y goes up. wood: [from, to, width], the trunk first.
// fans: a crown of leaves from one node: node, distance of the heads' corners, degrees between leaves, first angle
// (clockwise from there), leaf lengths. Neighbouring heads share a corner. solo: [from, tip, width, head length].
const levels = {
  full: () => {
    const T=[-10,0],F=[22,196],U=[-34,392],S=[196,292],L=[-194,360],U1=[-146,540],U2=[26,590],S2=[206,462],S1=[322,350]
    return { k: 1.05, ox: 444, oy: 920, twig: 19, round: 13,
      wood: [[T,F,64],[F,U,48],[F,S,42],[U,L,28],[U,U1,31],[U,U2,35],[S,S2,30],[S,S1,28]],
      fans: [[L,92,47,268,[150,157,165,147]],[U1,102,42,161,[168,175,163]],[U2,110,39,119,[174,190,176]],[S2,118,36,97,[180,193,182]],[S1,92,48,47,[156,166,154]]],
      solo: [[F,[-122,212],17,62],[F,[138,134],16,58],[S,[266,160],17,62],[U2,[128,518],15,56],[S2,[90,432],15,56]] }
  },
  // Five crowns, without the leaves that stand alone.
  medium: () => {
    const T=[-10,0],F=[22,190],U=[-40,372],S=[196,282],L=[-196,356],U1=[-150,540],U2=[30,590],S2=[214,462],S1=[322,320]
    return { k: 1.06, ox: 442, oy: 928, twig: 28, round: 16,
      wood: [[T,F,82],[F,U,62],[F,S,56],[U,L,40],[U,U1,42],[U,U2,46],[S,S2,42],[S,S1,40]],
      fans: [[L,92,56,235,[172,178,160]],[U1,98,47,160,[176,184,166]],[U2,104,45,122,[176,200,180]],[S2,106,42,98,[176,196,182]],[S1,92,54,36,[168,180,160]]],
      solo: [] }
  },
  // Three crowns of three.
  small: () => {
    const T=[-14,0],F=[16,220],U=[-34,420],S=[232,356],L=[-178,466],P=[24,566]
    return { k: 1.04, ox: 476, oy: 928, twig: 44, round: 22,
      wood: [[T,F,112],[F,U,88],[F,S,78],[U,L,66],[U,P,72]],
      fans: [[L,120,56,214,[222,232,206]],[P,124,56,130,[212,254,226]],[S,124,58,64,[226,250,216]]],
      solo: [] }
  },
  // The same three crowns, each filled in as one clump.
  tiny: () => {
    const T=[-14,0],F=[14,230],U=[-24,392],S=[236,344],L=[-218,450],P=[34,590]
    return { k: 1.08, ox: 476, oy: 916, twig: 0, round: 34, solid: true,
      wood: [[T,F,136],[F,U,106],[F,S,96],[U,L,88],[U,P,92]],
      fans: [[L,96,74,226,[164,178,160]],[P,102,74,156,[168,200,170]],[S,98,74,86,[168,190,160]]],
      solo: [] }
  },
}
const dir = (a,b) => { const l=Math.hypot(b[0]-a[0],b[1]-a[1]); return [(b[0]-a[0])/l,(b[1]-a[1])/l] }
function tree(level, colours = COLOURS) {
  const { k, ox, oy, twig, round, solid, wood, fans, solo } = levels[level]()
  const pt = p => `${(ox+p[0]*k).toFixed(1)} ${(oy-p[1]*k).toFixed(1)}`
  const line = ([a,b,w]) => `<path stroke-width="${(w*k).toFixed(1)}" d="M${pt(a)}L${pt(b)}"/>`
  const heads = [], stems = []
  for (const [n,r,step,first,lengths] of fans) lengths.forEach((len,i) => {
    const a=(first-step*i)*Math.PI/180, h=step/2*Math.PI/180, base=r*Math.cos(h)
    const at = (t,o=0) => [n[0]+Math.cos(a+o)*t, n[1]+Math.sin(a+o)*t]
    heads.push([at(len),at(r,h),solid?n:at(base+(len-base)*.2),at(r,-h)]); if(!solid) stems.push([n,at(base+(len-base)*.3),twig])
  })
  for (const [n,t,w,h] of solo) {
    const d=dir(n,t), at=(b,s)=>[t[0]-d[0]*b-d[1]*s, t[1]-d[1]*b+d[0]*s]
    heads.push([t,at(h,h*.5),at(h*.8,0),at(h,-h*.5)]); stems.push([n,at(h*.7,0),w])
  }
  // The trunk is round at the foot and pointed where the limbs part.
  const [T,F,w]=wood[0], d=dir(T,F), l=Math.hypot(F[0]-T[0],F[1]-T[1]), h=w/2, R=(h*k).toFixed(1)
  const tp=(t,o)=>pt([T[0]+d[0]*t-d[1]*o, T[1]+d[1]*t+d[0]*o])
  const trunk=`M${tp(0,-h)}A${R} ${R} 0 0 1 ${tp(0,h)}L${tp(l-h*.44,h)}L${tp(l+h*.8,0)}L${tp(l-h*.44,-h)}Z`
  return `<g stroke-linejoin="round"><g stroke="${colours.branch}" stroke-linecap="round">${[...stems,...wood.slice(1)].map(line).join('')}</g>`+
    `<path fill="${colours.trunk}" d="${trunk}"/><path fill="${colours.leaf}" stroke="${colours.leaf}" stroke-width="${round}" d="${heads.map(q=>'M'+q.map(pt).join('L')+'Z').join('')}"/></g>`
}
const svg = body => `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024">${body}</svg>\n`
function icon(level, inset, radius, margin = inset) {
  const side = 1024-2*inset, drawn = 1024-2*margin
  return svg(`<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#1c6b4a"/><stop offset="1" stop-color="#0a3325"/></linearGradient></defs>`+
    `<rect x="${inset}" y="${inset}" width="${side}" height="${side}" rx="${radius}" fill="url(#g)"/><g transform="translate(${margin} ${margin}) scale(${(drawn/1024).toFixed(4)})">${tree(level)}</g>`)
}

// The large ones have the margin and corners of Apple's icon shape. At 16 and 32 pixels macOS 27 takes no shape for its
// own and puts the icon on a grey plate, so those fill the square, which leaves only a thin edge of it.
const mac = { full: icon('full',100,185), medium: icon('medium',100,185), small: icon('small',0,192), tiny: icon('tiny',0,192) }
const macAt = pixels => mac[pixels <= 16 ? 'tiny' : pixels <= 48 ? 'small' : pixels <= 64 ? 'medium' : 'full']
// The menu bar colours a template image itself, so only its shape counts.
const black = { trunk: '#000', branch: '#000', leaf: '#000' }

const root = fileURLToPath(new URL('../../', import.meta.url))
const resources = join(root, 'app/Resources')
mkdirSync(resources, { recursive: true })
writeFileSync(join(root, 'packaging/icon/grove.svg'), mac.full)
// A tab on a sharp screen shows the 16 pixel favicon at 32, so it is the simplest drawing at both.
for (const app of ['browse', 'home']) writeFileSync(join(root, `crates/${app}/web/public/favicon.svg`), icon('tiny',0,220))
// Beside the reader's name, at 24 pixels, or 48 on a sharp screen.
writeFileSync(join(root, 'crates/browse/web/public/logo.svg'), icon('small',0,220))

// A phone cuts the corners itself, and shows what is transparent as black, so its icons fill the square.
const phoneTree = icon('full',0,0,72)

const work = mkdtempSync(join(tmpdir(), 'grove-icon-'))
const browser = await chromium.launch({ channel: 'chrome' })
try {
  const page = await browser.newPage()
  // Drawn on a canvas and not screenshotted: a screenshot right after a resize can come out torn.
  const png = async (drawing, pixels, path) => {
    const source = `data:image/svg+xml;base64,${Buffer.from(drawing).toString('base64')}`
    const url = await page.evaluate(async ([source, pixels]) => {
      const image = new Image(pixels, pixels)
      image.src = source
      await image.decode()
      const canvas = Object.assign(document.createElement('canvas'), { width: pixels, height: pixels })
      canvas.getContext('2d').drawImage(image, 0, 0, pixels, pixels)
      return canvas.toDataURL('image/png')
    }, [source, pixels])
    writeFileSync(path, Buffer.from(url.split(',')[1], 'base64'))
  }
  for (const folder of ['crates/browse/web/public', 'crates/classify/web/public', 'crates/home/web/public', 'crates/remote/src/share'])
    await png(phoneTree, 180, join(root, folder, 'apple-touch-icon.png'))
  const iconset = join(work, 'Grove.iconset')
  mkdirSync(iconset)
  for (const size of [16, 32, 128, 256, 512]) {
    await png(macAt(size), size, join(iconset, `icon_${size}x${size}.png`))
    await png(macAt(size * 2), size * 2, join(iconset, `icon_${size}x${size}@2x.png`))
  }
  execFileSync('iconutil', ['-c', 'icns', iconset, '-o', join(resources, 'Grove.icns')])
  await png(svg(tree('tiny', black)), 18, join(resources, 'MenuBar.png'))
  await png(svg(tree('small', black)), 36, join(resources, 'MenuBar@2x.png'))
} finally {
  await browser.close()
  rmSync(work, { recursive: true })
}
