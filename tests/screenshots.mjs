// Retakes the README pictures from a made-up setup: npm run build && node tests/screenshots.mjs
import fs from 'node:fs'
import { skill, start } from './rig.mjs'

const server = (name) => `"${name}":{"command":"npx","args":["-y","${name}-mcp"]}`
const claude = `# How I work

## Code

- Read the code before changing it.
- Prefer the smallest change that solves the task.
- No new dependency without saying why.

## Verification

- Run the tests and quote the result.
- If something was not checked, say so.

## Writing

- Answer first, details after.
- Plain words. No filler.
`
const home = {
  '.claude/CLAUDE.md': claude,
  '.codex/AGENTS.md': '# Working agreements\n\n## Code\n\n- Keep diffs small.\n\n## Testing\n\n- Test behavior, not internals.\n',
  '.cursor/rules/general.md': '# Editor rules\n\n## Style\n\n- Match the patterns already in the repo.\n',
  '.copilot/copilot-instructions.md': '# Copilot\n\n## Reviews\n\n- Flag risky changes first.\n',
  '.gemini/antigravity/.keep': '',
  '.claude/output-styles/plain.md': '---\nname: Plain words\ndescription: Short, direct answers\n---\n\nLead with the answer.\n',
  '.claude/skills/review-pr/SKILL.md': skill('review-pr', 'Review a change before merging'),
  '.claude/skills/write-up/SKILL.md': skill('write-up', 'Draft team updates and PR descriptions'),
  '.agents/skills/trace-bug/SKILL.md': skill('trace-bug', 'Reproduce a bug before fixing it'),
  '.agents/skills/ship-it/SKILL.md': skill('ship-it', 'Release checklist'),
  '.claude.json': `{"mcpServers":{${server('context7')},${server('playwright')},${server('postgres')}}}\n`,
  '.cursor/mcp.json': `{"mcpServers":{${server('context7')},${server('figma')}}}\n`,
  '.codex/config.toml': '[mcp_servers.context7]\ncommand = "npx"\nargs = ["-y", "context7-mcp"]\n',
  'code/storefront/.git/HEAD': 'ref: refs/heads/main',
  'code/storefront/AGENTS.md': '# Storefront\n\n- Keep pages accessible.\n',
}

const out = new URL('../screenshots/', import.meta.url).pathname
fs.mkdirSync(out, { recursive: true })
const rig = await start(home)
try {
  const size = { width: 1280, height: 860 }
  const page = await rig.open('main', size)
  const nav = page.getByRole('navigation')
  const dialog = page.getByRole('dialog')
  const shot = async (name, target = page) => {
    await page.mouse.move(0, 0)
    await page.waitForTimeout(400)
    await target.screenshot({ path: out + name + '.png', animations: 'disabled' })
  }

  await shot('overview')
  await shot('skills', page.getByRole('region', { name: 'Skill coverage' }))

  await page.getByLabel('New rule').fill('- Ask before deleting files.')
  for (const name of ['Claude Code', 'Codex', 'Cursor'])
    await page.locator('.composer').getByRole('button', { name, exact: true }).click()
  await page.getByLabel('New rule').press('Meta+Enter')
  await page.getByRole('button', { name: /Apply changes/ }).waitFor()
  await shot('review')
  await page.keyboard.press('Escape')
  await page.getByLabel('New rule').fill('')

  await nav.getByRole('button', { name: /MCP servers/ }).click()
  await shot('mcp')

  await page.getByRole('button', { name: 'New profile…' }).click()
  await dialog.getByLabel('Starting point').selectOption('Idea to feature')
  await shot('templates')
  await page.keyboard.press('Escape')

  const quick = await rig.open('capture', { width: 640, height: 430 })
  await quick.getByLabel('New rule').fill('- Prefer pnpm over npm.')
  await quick.waitForTimeout(400)
  await quick.screenshot({ path: out + 'quick-rule.png' })
} finally {
  await rig.stop()
}
