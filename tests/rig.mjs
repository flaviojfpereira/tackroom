// Opens the built window in WebKit, the engine of the real app, connected to the real Rust store in a throwaway home folder.
import { spawn } from 'node:child_process'
import fs from 'node:fs'
import http from 'node:http'
import os from 'node:os'
import path from 'node:path'
import { webkit } from 'playwright-core'

const root = path.resolve(import.meta.dirname, '..')
const types = { '.js': 'text/javascript', '.css': 'text/css', '.html': 'text/html' }

export function skill(name, about, text = 'Follow the steps.') {
  return `---\nname: ${name}\ndescription: ${about}\n---\n\n${text}\n`
}

export async function start(files, links = {}) {
  const home = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'tackroom-window-')))
  const at = (file) => path.join(home, file)
  for (const [file, text] of Object.entries(files)) {
    fs.mkdirSync(path.dirname(at(file)), { recursive: true })
    fs.writeFileSync(at(file), text)
  }
  for (const [link, target] of Object.entries(links)) {
    fs.mkdirSync(path.dirname(at(link)), { recursive: true })
    fs.symlinkSync(at(target), at(link))
  }
  const bridge = spawn(
    'cargo',
    [
      'test',
      '--manifest-path',
      root + '/src-tauri/Cargo.toml',
      'bridge::serve',
      '--',
      '--ignored',
      '--nocapture',
    ],
    { env: { ...process.env, TACKROOM_TEST_HOME: home } },
  )
  const port = await new Promise((resolve, reject) => {
    let out = ''
    const read = (data) => {
      out += data
      const found = /^port (\d+)$/m.exec(out)
      if (found) resolve(found[1])
    }
    bridge.stdout.on('data', read)
    bridge.stderr.on('data', read)
    bridge.on('exit', () => reject(new Error(out)))
  })
  const api = 'http://127.0.0.1:' + port
  const web = http.createServer((req, res) => {
    const file = path.join(root, 'dist', req.url === '/' ? 'index.html' : path.basename(req.url))
    const found = [file, path.join(root, 'dist/assets', path.basename(req.url))].find((f) => fs.existsSync(f))
    if (!found) return res.writeHead(404).end()
    res
      .writeHead(200, { 'content-type': types[path.extname(found)] ?? 'text/plain' })
      .end(fs.readFileSync(found))
  })
  await new Promise((ok) => web.listen(0, '127.0.0.1', ok))
  const browser = await webkit.launch()
  const problems = []
  const context = await browser.newContext({
    viewport: { width: 1160, height: 780 },
    deviceScaleFactor: 2,
    colorScheme: 'dark',
  })
  async function open(label = 'main', size) {
    const page = await context.newPage()
    if (size) await page.setViewportSize(size)
    page.on('pageerror', (e) => problems.push(e.message))
    await page.addInitScript(
      ({ label, api }) => {
        const callbacks = []
        const events = {}
        window.calls = []
        window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} }
        window.__TAURI_INTERNALS__ = {
          metadata: { currentWindow: { label }, currentWebview: { label, windowLabel: label } },
          transformCallback: (f) => callbacks.push(f) - 1,
          unregisterCallback() {},
          async invoke(cmd, args = {}) {
            window.calls.push([cmd, args])
            if (cmd === 'plugin:event|listen') return (events[args.event] ??= []).push(args.handler)
            if (cmd.startsWith('plugin:')) return cmd.includes('is_visible')
            const reply = await (
              await fetch(api, { method: 'POST', body: JSON.stringify({ cmd, args }) })
            ).json()
            if (reply.err) throw reply.err
            if (cmd === 'confirm' || cmd === 'manage')
              events.saved?.forEach((h) => callbacks[h]({ event: 'saved' }))
            return reply.ok
          },
        }
      },
      { label, api },
    )
    await page.goto('http://127.0.0.1:' + web.address().port)
    await page.waitForSelector('.composer')
    return page
  }
  async function stop() {
    await browser.close()
    web.close()
    bridge.removeAllListeners('exit')
    await fetch(api, { method: 'POST', body: '{"cmd":"quit"}' })
    fs.rmSync(home, { recursive: true })
    if (problems.length) throw new Error(problems.join('\n'))
  }
  return { open, stop, at, read: (file) => fs.readFileSync(at(file), 'utf8') }
}
