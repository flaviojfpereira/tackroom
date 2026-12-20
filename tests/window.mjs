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
  await page.keyboard.press('Meta+Enter')
  const apply = page.getByRole('button', { name: /Apply changes/ })
  await apply.waitFor()
  assert.ok(await apply.evaluate((b) => b === document.activeElement))
  assert.ok(await page.locator('.plus', { hasText: 'Always say please.' }).first().isVisible())
  assert.equal(await page.locator('.diff', { hasText: 'Rule number 20.' }).count(), 0)
  assert.equal(read('.claude/CLAUDE.md'), before)
  await page.getByRole('button', { name: 'Side by side' }).first().click()
  await page.keyboard.press('Meta+Enter')
  await page.getByRole('status').getByText('Saved').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), before + '\nAlways say please.\n')
  assert.equal(read('.codex/AGENTS.md'), home['.codex/AGENTS.md'] + '\nAlways say please.\n')
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click()
  await page.getByText('Undone').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), before)
  assert.equal(read('.codex/AGENTS.md'), home['.codex/AGENTS.md'])
})

test('on a Mac without any tool files, the first rule creates them', async (t) => {
  const { page, read, at } = await session(t, {})
  assert.equal(await page.getByText('No instructions yet. Write the first one.').count(), 4)
  for (const folder of ['.claude', '.codex', '.gemini', '.copilot']) assert.ok(!fs.existsSync(at(folder)))
  const box = page.getByLabel('New rule')
  await box.fill('Always say please.')
  for (const name of ['Claude Code', 'Codex', 'Antigravity', 'Copilot']) await tool(page, name).click()
  await box.press('Meta+Enter')
  await page.getByRole('button', { name: /Apply changes/ }).click()
  await page.getByRole('status').getByText('Saved').waitFor()
  for (const file of [
    '.claude/CLAUDE.md',
    '.codex/AGENTS.md',
    '.gemini/GEMINI.md',
    '.copilot/copilot-instructions.md',
  ])
    assert.equal(read(file).trim(), 'Always say please.')
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click()
  await page.getByText('Undone').waitFor()
  assert.ok(!fs.existsSync(at('.claude/CLAUDE.md')))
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
  await page.getByRole('button', { name: 'Add projects…' }).click()
  const claude = page.getByRole('region', { name: 'Claude Code' })
  await claude.getByRole('button', { name: /^AGENTS\.md/ }).waitFor()
  await claude.getByRole('button', { name: 'CLAUDE.md' }).waitFor()
  const options = page.getByRole('button', { name: 'Options for shop' })
  await options.click()
  await page.getByRole('button', { name: 'Remove from this list' }).click()
  await options.waitFor({ state: 'detached' })
  assert.ok(fs.existsSync(at('code/shop/AGENTS.md')))
})

test('several projects are added at once, and equal names and lost folders are clear', async (t) => {
  const { page, at } = await session(t, { ...home, 'old/shop/AGENTS.md': '# Old\n' })
  const projects = page.getByRole('region', { name: 'Projects' })
  await page.getByRole('button', { name: 'Add projects…' }).click()
  await page.getByText('Added 2 projects').waitFor()
  fs.rmSync(at('old'), { recursive: true })
  await page.getByRole('button', { name: 'Look again' }).click()
  await projects.getByRole('button', { name: 'shop Folder is gone' }).waitFor()
  assert.ok(await projects.getByRole('button', { name: 'shop Folder is gone' }).isDisabled())
  await projects.getByRole('button', { name: 'shop code' }).click()
  await page.getByRole('region', { name: 'Codex' }).getByText('./AGENTS.md').waitFor()
})

test('a project snapshot sits under its project and shows what changed since', async (t) => {
  const { page, read } = await session(t)
  await page.getByRole('button', { name: 'Add projects…' }).click()
  await page.getByRole('button', { name: 'Options for shop' }).click()
  await page.getByRole('button', { name: 'Save a snapshot…' }).click()
  await page.getByLabel('Name').press('Enter')
  await page.getByText('is a saved copy').waitFor()
  await page.getByRole('button', { name: 'No differences' }).waitFor()
  assert.equal(await page.getByRole('button', { name: 'Use this profile…' }).count(), 0)
  assert.equal(read('code/shop/AGENTS.md'), home['code/shop/AGENTS.md'])
})

test('a new profile is made, loses a skill, is used, and Daily brings everything back', async (t) => {
  const { page, read, at } = await session(t, home, {
    '.agents/skills/tidy': '.claude/skills/tidy',
  })
  const there = () => [
    fs.existsSync(at('.claude/skills/tidy/SKILL.md')),
    fs.existsSync(at('.agents/skills/tidy/SKILL.md')),
  ]
  const personal = page.getByRole('region', { name: 'Personal' })
  await personal.getByRole('button', { name: /Daily\s*In use/ }).waitFor()
  await personal.getByRole('button', { name: 'New profile…' }).click()
  await page.getByLabel('Name').fill('Focus')
  await page.getByLabel('Name').press('Enter')
  await page.getByText('Focus is not in use. Your tools follow Daily.').waitFor()

  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Skills/ })
    .click()
  await page.getByRole('switch', { name: 'tidy', checked: true }).click()
  await page.getByRole('switch', { name: 'tidy', checked: false }).waitFor()
  await page.getByRole('button', { name: '1 difference' }).waitFor()
  assert.deepEqual(there(), [true, true])

  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Instructions/ })
    .click()
  await page.locator('.row .entry', { hasText: 'CLAUDE.md' }).click()
  await page.getByLabel('File text').fill('try this\n')
  await page.keyboard.press('Meta+Enter')
  await page.getByRole('button', { name: /Save in Focus/ }).press('Enter')
  await page.getByRole('status').getByText('Saved in Focus').waitFor()
  assert.equal(read('.claude/CLAUDE.md'), home['.claude/CLAUDE.md'])

  await page.getByRole('button', { name: 'Use this profile…' }).click()
  await page.getByRole('dialog').getByText('Turns off tidy').waitFor()
  await page.getByRole('dialog').getByText('Changes 1 file.').waitFor()
  await page.getByRole('button', { name: /Use it/ }).press('Enter')
  await page.getByText('Your tools now use Focus').waitFor()
  await page.getByText('Switched to Focus').waitFor()
  await page.getByText('Turned off tidy · only in Focus').waitFor()
  assert.deepEqual(there(), [false, false])
  assert.equal(read('.claude/CLAUDE.md'), 'try this\n')

  await personal.getByRole('button', { name: 'Options for Daily' }).click()
  await page.getByRole('button', { name: 'Use this profile…' }).click()
  await page.getByRole('button', { name: /Use it/ }).press('Enter')
  await page.getByText('Your tools now use Daily').waitFor()
  assert.deepEqual(there(), [true, true])
  assert.equal(read('.claude/CLAUDE.md'), home['.claude/CLAUDE.md'])
})

test('turning off a skill your tools use asks first, and Undo brings it back', async (t) => {
  const { page, at } = await session(t)
  const file = at('.claude/skills/tidy/SKILL.md')
  await page
    .getByRole('navigation')
    .getByRole('button', { name: /Skills/ })
    .click()
  await page.getByRole('switch', { name: 'tidy' }).click()
  await page.getByRole('dialog').getByText('Takes it away from Claude Code.').waitFor()
  assert.ok(fs.existsSync(file))
  await page.getByRole('button', { name: /^Turn off/ }).press('Enter')
  await page.getByRole('status').getByText('Turned off tidy').waitFor()
  assert.ok(!fs.existsSync(file))
  await page.getByRole('status').getByRole('button', { name: 'Undo' }).click()
  await page.getByText('Undone').waitFor()
  assert.equal(fs.readFileSync(file, 'utf8'), home['.claude/skills/tidy/SKILL.md'])
})

test('a profile is renamed, archived and deleted from its own menu', async (t) => {
  const { page } = await session(t)
  const pick = async (who, what) => {
    await page.getByRole('button', { name: 'Options for ' + who }).click()
    await page.getByRole('button', { name: what }).click()
  }
  await page.getByRole('button', { name: 'New profile…' }).click()
  await page.getByLabel('Name').fill('Daily')
  await page.getByLabel('Name').press('Enter')
  await page.getByText('There is already a Daily').waitFor()
  await page.getByLabel('Name').fill('Trial')
  await page.getByLabel('Name').press('Enter')
  await pick('Trial', 'Rename…')
  await page.getByLabel('Name').fill('Work')
  await page.getByLabel('Name').press('Enter')
  await pick('Work', 'Archive')
  await page.getByText('is not in use').waitFor({ state: 'detached' })
  await page.getByText('Archived').click()
  await pick('Work', 'Delete…')
  await page.getByRole('dialog').getByRole('button', { name: 'Delete', exact: true }).click()
  await page.getByText('Archived').waitFor({ state: 'detached' })
  await page.getByRole('button', { name: /Daily\s*In use/ }).waitFor()
})
