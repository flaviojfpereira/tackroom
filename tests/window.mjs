import assert from 'node:assert/strict'
import fs from 'node:fs'
import { test } from 'node:test'
import { skill, start } from './rig.mjs'

const long = Array.from({ length: 60 }, (_, i) => `- Rule number ${i + 1}.`).join('\n')
const home = {
  '.claude/CLAUDE.md': `@RTK.md\n\n# Rules\n\n## Work\n\n- Read first.\n\n## Done\n\n${long}\n`,
  '.claude/RTK.md': '# RTK\n',
  '.codex/AGENTS.md': '# Codex\n\n- Be brief.\n',
  '.claude/skills/tidy/SKILL.md': skill('tidy', 'Clean up code', 'Step one.\nUse the zebra helper.'),
  'code/shop/.git/HEAD': 'ref',
  'code/shop/AGENTS.md': '# Shop\n',
}
const tool = (page, name) => page.locator('.composer').getByRole('button', { name, exact: true })

async function session(t, files = home, links) {
  const rig = await start(files, links)
  t.after(rig.stop)
  return { ...rig, page: await rig.open() }
}

test('a rule typed once lands in the files after ⌘↩ twice, and Undo takes it back', async (t) => {
  const { page, read } = await session(t)
  const before = read('.claude/CLAUDE.md')
  const box = page.getByLabel('New rule')
  await box.click()
  await box.fill('Always say please.')
  await page.getByText('Pick a tool first').waitFor()
  await tool(page, 'Claude Code').click()
  await tool(page, 'Codex').click()
  await box.press('Meta+Enter')
  const apply = page.getByRole('button', { name: /Apply changes/ })
  await apply.waitFor()
  assert.ok(await apply.evaluate((b) => b === document.activeElement))
  assert.ok(await page.locator('.plus', { hasText: 'Always say please.' }).first().isVisible())
  assert.equal(await page.locator('.diff', { hasText: 'Rule number 20.' }).count(), 0)
  assert.equal(read('.claude/CLAUDE.md'), before)
  await page.keyboard.press('Meta+Enter')
  await page.getByRole('status').getByText('Saved').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), before + '\nAlways say please.\n')
  assert.equal(read('.codex/AGENTS.md'), home['.codex/AGENTS.md'] + '\nAlways say please.\n')
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click()
  await page.getByText('Undone').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), before)
  assert.equal(read('.codex/AGENTS.md'), home['.codex/AGENTS.md'])
})

test('a rule goes under the chosen heading, and Escape in the review saves nothing', async (t) => {
  const { page, read } = await session(t)
  const box = page.getByLabel('New rule')
  await box.fill('- Ask when unsure.')
  await tool(page, 'Claude Code').click()
  await page.getByLabel('Where in the file').selectOption('## Work')
  await box.press('Meta+Enter')
  await page.getByRole('dialog').waitFor()
  await page.keyboard.press('Escape')
  await page.getByRole('dialog').waitFor({ state: 'detached' })
  assert.equal(read('.claude/CLAUDE.md'), home['.claude/CLAUDE.md'])
  assert.equal(await box.inputValue(), '- Ask when unsure.')
  await box.press('Meta+Enter')
  await page.getByRole('button', { name: /Apply changes/ }).press('Enter')
  await page.getByRole('status').waitFor()
  assert.match(read('.claude/CLAUDE.md'), /- Read first\.\n- Ask when unsure\.\n\n## Done/)
})

test('filtering the list never changes who gets the rule', async (t) => {
  const { page } = await session(t)
  await page.getByLabel('New rule').click()
  await tool(page, 'Claude Code').click()
  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Instructions/ })
    .click()
  await page.locator('.filters').getByRole('button', { name: /Codex/ }).click()
  await page.getByLabel('New rule').click()
  const on = page.locator('.composer [aria-pressed=true]')
  assert.deepEqual(await on.allInnerTexts(), ['Claude Code'])
  await page.reload()
  await page.getByLabel('New rule').click()
  assert.deepEqual(await on.allInnerTexts(), ['Claude Code'])
})

test('text that was not saved survives closing the app and is marked in the list', async (t) => {
  const { page, read } = await session(t)
  await page.getByRole('button', { name: /^CLAUDE\.md/ }).click()
  await page.getByLabel('File text').fill('half done')
  await page.reload()
  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Instructions/ })
    .click()
  await page.locator('.row', { hasText: 'CLAUDE.md' }).getByText('Unsaved').waitFor()
  await page.locator('.row .entry', { hasText: 'CLAUDE.md' }).click()
  assert.equal(await page.getByLabel('File text').inputValue(), 'half done')
  assert.equal(read('.claude/CLAUDE.md'), home['.claude/CLAUDE.md'])
})

test('search opens with Enter, jumps to the words, and a skill can be changed', async (t) => {
  const { page, read } = await session(t)
  await page.keyboard.press('Meta+k')
  await page.getByLabel('Search', { exact: true }).fill('zebra')
  await page.locator('mark', { hasText: 'zebra' }).waitFor()
  await page.keyboard.press('Enter')
  const area = page.getByLabel('File text')
  await area.waitFor()
  assert.equal(await area.evaluate((a) => a.value.slice(a.selectionStart, a.selectionEnd)), 'zebra')
  await area.fill(home['.claude/skills/tidy/SKILL.md'].replace('zebra', 'lion'))
  await page.keyboard.press('Meta+Enter')
  await page.getByRole('button', { name: /Apply changes/ }).press('Enter')
  await page.getByRole('status').waitFor()
  assert.match(read('.claude/skills/tidy/SKILL.md'), /lion/)
})

test('a long file scrolls to the searched words', async (t) => {
  const { page } = await session(t)
  await page.getByLabel('Search', { exact: true }).fill('number 47')
  await page.keyboard.press('Enter')
  const area = page.getByLabel('File text')
  await area.waitFor()
  const [top, view, full] = await area.evaluate((a) => [a.scrollTop, a.clientHeight, a.scrollHeight])
  const line = (full * 55) / 69
  assert.ok(top > 0 && line > top && line < top + view, `${line} not in ${top}..${top + view}`)
})

test('a skill is copied from the menu in two clicks', async (t) => {
  const { page, read } = await session(t)
  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Skills/ })
    .click()
  await page.locator('.row .entry', { hasText: 'tidy' }).click()
  await page.getByRole('button', { name: 'Copy to…' }).click()
  await page.locator('.sheet').getByRole('button', { name: 'Codex' }).click()
  await page.getByRole('button', { name: /Apply changes/ }).click()
  await page.getByRole('status').waitFor()
  assert.equal(read('.agents/skills/tidy/SKILL.md'), home['.claude/skills/tidy/SKILL.md'])
})

test('a project shows shared files, personal rules, and can leave the list', async (t) => {
  const { page, at } = await session(t, home, { 'code/shop/CLAUDE.md': 'code/shop/AGENTS.md' })
  await page.getByRole('button', { name: 'Open project…' }).click()
  const claude = page.getByRole('region', { name: 'Claude Code' })
  await claude.getByRole('button', { name: /^AGENTS\.md/ }).waitFor()
  await claude.getByRole('button', { name: 'CLAUDE.md' }).waitFor()
  await page.getByRole('button', { name: 'Remove shop from the list' }).click()
  await page.getByRole('button', { name: 'Remove shop from the list' }).waitFor({ state: 'detached' })
  assert.ok(fs.existsSync(at('code/shop/AGENTS.md')))
})

test('profiles stay hidden until there is a second one', async (t) => {
  const { page, read } = await session(t)
  assert.equal(await page.getByText('Profiles', { exact: true }).count(), 0)
  await page.getByRole('button', { name: 'New profile…' }).click()
  await page.getByRole('button', { name: 'Review' }).click()
  await page.getByRole('button', { name: /Save Experimental/ }).click()
  await page.getByText('Profiles', { exact: true }).waitFor()
  await page.getByRole('button', { name: /^CLAUDE\.md/ }).click()
  await page.getByLabel('File text').fill('try this\n')
  await page.keyboard.press('Meta+Enter')
  await page.getByRole('button', { name: /Save draft/ }).press('Enter')
  await page.getByText('Saved in Experimental').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), home['.claude/CLAUDE.md'])
})
