// film_smart.mjs WORK SCENE [T...]: films a scene of smart.html into WORK/SCENE/00000.png ..., or, with times given,
// takes only those stills (WORK/still-SCENE-T.png). WORK holds smart.html, timing.js, plate_smart.png and fonts/.
// A frame that is the same as the one before it is not taken again. Needs Playwright and its Chromium.
import { createRequire } from "module"
import { linkSync, mkdirSync, rmSync } from "fs"
const { chromium } = createRequire("/")("playwright")
const [work, scene, ...times] = process.argv.slice(2)
const browser = await chromium.launch()
const page = await browser.newPage({ viewport: { width: 1920, height: 1080 } })
await page.goto(`file://${work}/smart.html`)
await page.evaluate(() => Promise.all([...document.fonts].map(f => f.load())))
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
