// Types and clicks in the real windows, the way a person does. Used by fresh-mac.sh.
function run([step, text]) {
  const events = Application('System Events')
  const app = events.processes.byName('tackroom')
  const wait = (what, look) => {
    for (let i = 0; i < 20; i++) {
      const found = look()
      if (found) return found
      delay(0.5)
    }
    throw new Error('Not found: ' + what)
  }
  const window = (title) => wait('window ' + title, () => app.windows().find((w) => w.name() === title))
  const button = (title, name) =>
    wait('button ' + name, () =>
      window(title)
        .entireContents()
        .find((e) => {
          try {
            return ['AXButton', 'AXCheckBox'].includes(e.role()) && e.title()?.startsWith(name)
          } catch {
            return false
          }
        }),
    )
  const save = () => events.keyCode(36, { using: 'command down' })
  if (step === 'rule') {
    Application('Finder').activate()
    delay(1)
    events.keyCode(49, { using: ['command down', 'shift down'] })
    window('New instruction')
    delay(1)
    events.keystroke(text)
    for (const name of ['Claude Code', 'Codex']) button('New instruction', name).click()
    delay(1)
    save()
    button('New instruction', 'Apply')
    save()
  }
  if (step === 'undo') {
    app.frontmost = true
    button('Tackroom', 'Undo').click()
    delay(2)
    save()
  }
}
