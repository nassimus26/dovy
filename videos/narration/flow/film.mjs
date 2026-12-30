// film.mjs WORK SCENE [T...]: films a scene of db.html into WORK/SCENE/00000.png ..., or only the stills at T
// (a number of seconds, or a part of the scene such as 40%). Several scenes: names joined by commas.
import { createRequire } from "module"
import { mkdirSync, rmSync, linkSync } from "fs"
const { chromium } = createRequire("/")("playwright")
const [work, names, ...times] = process.argv.slice(2)
const browser = await chromium.launch(), page = await browser.newPage({ viewport: { width: 1920, height: 1080 } })
page.on("pageerror", e => console.log("ERROR", e.message))
await page.goto(`file://${work}/db.html`)
await page.evaluate(() => Promise.all([...document.fonts].map(f => f.load())))
// every picture on the page is decoded before the photograph
const ready = () => page.evaluate(() => Promise.all([...document.querySelectorAll("image")].map(i => i.decode().catch(() => console.log("no picture", i.getAttribute("href"))))))
page.on("console", m => console.log(m.text()))
for (const scene of names.split(",")) {
  const frames = await page.evaluate(s => TIMING[s].frames, scene)
  await page.evaluate(s => { last = ""; draw(s, 0) }, scene); await page.screenshot()
  if (times.length) for (const p of times) {
    const t = p.endsWith("%") ? parseFloat(p) / 100 * frames / 30 : +p
    await page.evaluate(([s, t]) => draw(s, t), [scene, t]); await ready(); await page.screenshot({ path: `${work}/still/${scene}-${p.replace("%", "")}.jpg`, type: "jpeg", quality: 88 })
  } else {
    const dir = `${work}/f/${scene}`, name = i => `${dir}/${String(i).padStart(5, "0")}.jpg`
    rmSync(dir, { recursive: true, force: true }); mkdirSync(dir, { recursive: true })
    for (let i = 0; i < frames; i++) {
      if (await page.evaluate(([s, t]) => draw(s, t), [scene, i / 30]) || i == 0) { await ready(); await page.screenshot({ path: name(i), type: "jpeg", quality: 97 }) } else linkSync(name(i - 1), name(i)) }
    console.log(scene, frames) } }
await browser.close()
