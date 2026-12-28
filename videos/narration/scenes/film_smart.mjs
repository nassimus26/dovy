// film_smart.mjs WORK SCENE [T...]: films a scene of smart.html into WORK/SCENE/00000.png ..., or, with times given,
// takes only those stills (WORK/still-SCENE-T.png). WORK holds smart.html (or smart_mobile.html), smart_common.js, timing.js, plate_smart.png and fonts/.
// A frame that is the same as the one before it is not taken again. Needs Playwright and its Chromium.
import { createRequire } from "module"
import { existsSync, linkSync, mkdirSync, rmSync } from "fs"
const { chromium } = createRequire("/")("playwright")
const [work, scene, ...times] = process.argv.slice(2)
const browser = await chromium.launch()
const mobile = existsSync(`${work}/smart_mobile.html`)          // a WORK with smart_mobile.html is the phone's
const page = await browser.newPage({ viewport: mobile ? { width: 1080, height: 1920 } : { width: 1920, height: 1080 } })
await page.goto(`file://${work}/${mobile ? "smart_mobile" : "smart"}.html`)
await page.evaluate(() => Promise.all([...document.fonts].map(f => f.load())))
// The scene's background must be there before the first frame: a page without it is white, and three white frames once
// got into the video.
await page.evaluate(s => { draw(s, 0); return Promise.all([getComputedStyle(document.body), ...[...document.querySelectorAll(".cut")].map(e => getComputedStyle(e))]
  .map(c => c.backgroundImage.match(/url\("(.*)"\)/)?.[1]).filter(Boolean).map(u => { const i = new Image(); i.src = u; return i.decode() })) }, scene)
await page.waitForTimeout(500); await page.screenshot()
if (times.length) for (const t of times) {
  await page.evaluate(([s, t]) => draw(s, t), [scene, +t]); await page.screenshot({ path: `${work}/still-${scene}-${t}.png` })
} else {
  const dir = `${work}/${scene}`, name = i => `${dir}/${String(i).padStart(5, "0")}.png`
  rmSync(dir, { recursive: true, force: true }); mkdirSync(dir)
  const frames = await page.evaluate(s => TIMING[s].frames, scene)
  let taken = 0
  for (let i = 0; i < frames; i++) {
    if (await page.evaluate(([s, t]) => draw(s, t), [scene, i / 30]) || i == 0) { await page.screenshot({ path: name(i) }); taken++ }
    else linkSync(name(i - 1), name(i))
  }
  console.log(scene, frames, "frames,", taken, "taken")
}
await browser.close()
