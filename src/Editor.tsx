import { useEffect, useRef, useState, useMemo, type ReactNode } from 'react'
import { diffLines } from 'diff'
import { X, ArrowUp, Check, Columns2, Plus, Rows2 } from 'lucide-react'
import {
  agents,
  basename,
  Menu,
  Readers,
  Worker,
  type Agent,
  type Snapshot,
  type Edit,
  type Change,
  type Request,
} from './library'

export function Modal({
  title,
  children,
  close,
  busy = false,
}: {
  title: string
  children: ReactNode
  close: () => void
  busy?: boolean
}) {
  const ref = useRef<HTMLDialogElement>(null)
  useEffect(() => {
    const d = ref.current!
    d.showModal()
    const name = d.querySelector<HTMLInputElement>('.flow > input[type=text]')
    if (name) name.select()
    else d.querySelector<HTMLButtonElement>('footer .primary')?.focus()
    return () => d.close()
  }, [])
  return (
    <dialog
      ref={ref}
      onCancel={(e) => {
        e.preventDefault()
        if (!busy) close()
      }}
      onKeyDown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
          e.preventDefault()
          if (!e.repeat) ref.current!.querySelector<HTMLButtonElement>('footer .primary')?.click()
        }
      }}
    >
      <div className="bar dialoghead">
        <h2>{title}</h2>
        <i />
        <button aria-label="Close" disabled={busy} onClick={close}>
          <X />
        </button>
      </div>
      {children}
    </dialog>
  )
}
export function Comparison({ edit }: { edit: Edit }) {
  const [split, setSplit] = useState(false)
  const [full, setFull] = useState(false)
  const parts = useMemo(
    () =>
      diffLines(edit.before ?? '', edit.after ?? '', { timeout: 180 }) ?? [
        { removed: true, added: false, value: edit.before ?? '' },
        { removed: false, added: true, value: edit.after ?? '' },
      ],
    [edit.before, edit.after],
  )
  let left = 0,
    right = 0
  return (
    <div className="comparison">
      <div className="bar">
        <small>{edit.before === null ? 'New' : edit.after === null ? 'Remove' : 'Before → After'}</small>
        <i />
        {edit.before !== null && edit.after !== null && (
          <button onClick={() => setFull(!full)}>{full ? 'Only changes' : 'Whole file'}</button>
        )}
        <button onClick={() => setSplit(!split)}>
          {split ? <Rows2 /> : <Columns2 />}
          {split ? 'Unified' : 'Side by side'}
        </button>
      </div>
      <div className={split ? 'diff split' : 'diff'}>
        {parts.map((part, i) => {
          if (split && part.added && parts[i - 1]?.removed) return null
          function lines(text: string) {
            const rows = text.split('\n')
            if (rows.at(-1) === '') rows.pop()
            return rows
          }
          const rows = lines(part.value)
          const old = part.added ? [] : rows
          const next = part.removed ? (split && parts[i + 1]?.added ? lines(parts[i + 1].value) : []) : rows
          const a = left,
            b = right
          left += old.length
          right += next.length
          const head = i ? 3 : 0
          const cells = (
            list: string[],
            start: number,
            sign: string,
            tail = list.length - (parts[i + 1] ? 3 : 0),
          ) => (
            <div>
              {list.map((line, n) =>
                !full && sign === ' ' && n >= head && n < tail ? (
                  n === head && <small key={n}>⋯ {tail - head} unchanged lines</small>
                ) : (
                  <div key={n}>
                    <div className={sign === '+' ? 'plus' : sign === '−' ? 'minus' : ''}>
                      <span>
                        {start + n + 1} {sign}
                      </span>
                      {line || ' '}
                    </div>
                  </div>
                ),
              )}
            </div>
          )
          return (
            <section key={i}>
              {split && cells(old, a, part.removed ? '−' : ' ')}
              {split
                ? cells(next, b, part.added || part.removed ? '+' : ' ')
                : cells(rows, part.removed ? a : b, part.added ? '+' : part.removed ? '−' : ' ')}
            </section>
          )
        })}
      </div>
    </div>
  )
}
function Resource({ edit }: { edit: Edit }) {
  const [open, setOpen] = useState(false)
  return (
    <details onToggle={(e) => setOpen(e.currentTarget.open)}>
      <summary>Compare {edit.path}</summary>
      {open && <Comparison edit={edit} />}
    </details>
  )
}
export function Difference({ change: c, display }: { change: Change; display: (path: string) => string }) {
  return (
    <section className="change">
      <div className="bar">
        <b>{basename(c.path)}</b>
        <code className="cut">{display(c.path)}</code>
        <i />
        {c.readers.length > 1 && <small>Read by {c.readers.length} tools</small>}
        <Readers list={c.readers} />
      </div>
      {c.conflict && (
        <details className="warn">
          <summary>This file changed in both places · show the version they started from</summary>
          <pre>{c.base ?? 'The file did not exist yet'}</pre>
        </details>
      )}
      {c.before !== c.after && <Comparison edit={c} />}
      {(c.before === c.after || c.resources.length > 1) && (
        <details open={c.before === c.after}>
          <summary>In the folder · {c.resources.length}</summary>
          {c.resources.map((r) => (
            <code key={r}>{r}</code>
          ))}
        </details>
      )}
      {c.supporting.map((edit) => (
        <Resource key={edit.path} edit={edit} />
      ))}
    </section>
  )
}

export const frontMatter = /^---\r?\n[\s\S]*?\r?\n(?:---|\.\.\.)(?:\r?\n|$)/

/** Headings of a Markdown file, without comments in metadata or examples in code blocks. */
export function headings(lines: string[]) {
  const header = lines[0] === '---' ? lines.findIndex((l, i) => i > 0 && (l === '---' || l === '...')) : -1
  let fence = ''
  return lines.flatMap((line, at) => {
    if (at <= header) return []
    const mark = /^\s*(```|~~~)/.exec(line)?.[1]
    if (mark) fence = fence === mark ? '' : fence || mark
    const level = /^(#{1,6}) +\S/.exec(line)?.[1].length
    return !fence && level ? [{ at, level, title: line.trim() }] : []
  })
}
/** Adds the rule at the end of the section, or of the file when there is no such heading. */
export function insert(before: string, rule: string, heading: string) {
  const lines = before.split(/\r?\n/)
  const all = headings(lines)
  if (heading === 'start') {
    const front = frontMatter.exec(before)?.[0] ?? ''
    const nl = before.includes('\r\n') ? '\r\n' : '\n'
    return (
      front +
      (front && !front.endsWith('\n') ? nl : '') +
      rule.trim().replace(/\r?\n/g, nl) +
      nl +
      (before.length > front.length ? nl : '') +
      before.slice(front.length)
    )
  }
  const from = all.findIndex((h) => h.title === heading || String(h.at) === heading)
  let end =
    from < 0
      ? lines.length
      : (all.slice(from + 1).find((h) => h.level <= all[from].level)?.at ?? lines.length)
  const rest = lines.slice(end)
  while (end > 0 && !lines[end - 1].trim()) end--
  const bullet = /^\s*[-*] /
  const gap = !end || (bullet.test(lines[end - 1]) && bullet.test(rule)) ? [] : ['']
  const out = [...lines.slice(0, end), ...gap, ...rule.trim().split(/\r?\n/), '', ...rest]
  return out.join(before.includes('\r\n') ? '\r\n' : '\n')
}

export type Placement = {
  profile: number
  draft: boolean
  rule: string
  transfer?: string
  edits: (Edit & { position: string; manual?: boolean })[]
}

function choices(before: string) {
  const sections = headings(before.split(/\r?\n/))
  return [
    { value: '', label: 'At the end' },
    { value: 'start', label: 'At the beginning' },
    ...sections.map((h) => ({
      value: String(h.at),
      label: 'Under ' + h.title.replace(/^#+ /, '') + ' · line ' + (h.at + 1),
    })),
  ]
}

export function PlacementEditor({
  draft,
  update,
  review,
  close,
  display,
  data,
  busy,
  error,
}: {
  draft: Placement
  update: (next: Placement) => void
  review: () => void
  close: () => void
  display: (path: string) => string
  data: Snapshot
  busy: boolean
  error: ReactNode
}) {
  const [index, setIndex] = useState(0)
  const { edits, rule } = draft
  const stale = draft.profile !== data.workspace.selected || draft.draft !== data.workspace.draft
  const edit = edits[index]
  const before = edit.before ?? ''
  const options = useMemo(() => choices(before), [before])
  const area = useRef<HTMLTextAreaElement>(null)
  function change(part: Partial<Placement['edits'][number]>) {
    update({ ...draft, edits: edits.map((e, i) => (i === index ? { ...e, ...part } : e)) })
  }
  function position(value: string) {
    const after = insert(before, rule, value)
    change({ position: value, after, manual: false })
  }
  useEffect(() => {
    const box = area.current
    if (!box || edit.manual) return
    const at = edit.position === '' ? box.value.lastIndexOf(rule) : box.value.indexOf(rule)
    if (at < 0) return
    box.focus()
    box.setSelectionRange(at, at + rule.length)
    box.scrollTop = Math.max(
      0,
      (box.value.slice(0, at).split('\n').length - 4) * parseFloat(getComputedStyle(box).lineHeight),
    )
  }, [index, edit.position, edit.manual, rule])
  return (
    <Modal title="Place instruction" close={close} busy={busy}>
      <div className="flow">
        {draft.transfer && <p className="note">{draft.transfer}</p>}
        <div className="bar wrap">
          {edits.map((e, i) => (
            <button
              key={e.path}
              aria-pressed={i === index}
              onClick={() => setIndex(i)}
            >
              <Readers list={data.inventory.files[e.path]?.readers ?? []} />
              {basename(e.path)}
            </button>
          ))}
        </div>
        <code>{display(edit.path)}</code>
        <div className="bar wrap">
          {edit.manual ? (
            <button className="secondary" onClick={() => position(edit.position)}>
              Reset manual edits
            </button>
          ) : (
            <select aria-label="Placement" value={edit.position} onChange={(e) => position(e.target.value)}>
              {options.map((o) => (
                <option key={o.value} value={o.value}>
                  {o.label}
                </option>
              ))}
            </select>
          )}
        </div>
        <textarea
          ref={area}
          aria-label="Proposed instructions"
          spellCheck={false}
          className="source"
          value={edit.after ?? ''}
          onChange={(e) =>
            change({
              after: before.includes('\r\n') ? e.target.value.replace(/\n/g, '\r\n') : e.target.value,
              manual: true,
            })
          }
        />
      </div>
      {stale && <p className="note warn">The active profile changed. Reopen placement before saving.</p>}
      {error}
      <footer>
        <button onClick={close} disabled={busy}>
          Cancel
        </button>
        <i />
        <button
          className="primary"
          disabled={busy || stale || edits.some((e) => !e.after?.trim())}
          onClick={review}
        >
          Review changes
        </button>
      </footer>
    </Modal>
  )
}

export function Composer({
  place,
  data,
  visible,
  showTool,
  review,
  scope,
  compact,
  disabled,
  named,
}: {
  data: Snapshot
  visible: Agent[]
  showTool: (agent: Agent) => void
  place: (draft: Placement) => void
  review: (req: Request) => void
  scope: string
  compact: boolean
  disabled: boolean
  named: boolean
}) {
  const { destinations, files } = data.inventory
  const { selected, profiles } = data.workspace
  const key = JSON.stringify(['compose', scope, selected, compact])
  const [text, setText] = useState(() => localStorage.getItem(key) ?? '')
  const [chosen, setChosen] = useState<Agent[]>(() => JSON.parse(localStorage.getItem('targets') ?? '[]'))
  const [heading, setHeading] = useState('')
  const [active, setActive] = useState(compact)
  const ref = useRef<HTMLDivElement>(null)
  const open = active || !!text
  useEffect(() => localStorage.setItem('targets', JSON.stringify(chosen)), [chosen])
  useEffect(() => {
    if (compact || !active) return
    const away = (e: Event) => {
      if (!ref.current?.contains(e.target as Node)) setActive(false)
    }
    document.addEventListener('pointerdown', away)
    return () => document.removeEventListener('pointerdown', away)
  }, [active, compact])
  const usable = visible.filter((a) => files[destinations[a]] && !files[destinations[a]].locked)
  const hiddenTools = agents.filter((a) => !visible.includes(a))
  const picked = chosen.filter((a) => usable.includes(a))
  const targets = [...new Set(picked.map((a) => destinations[a]))]
  // A file that imports another target would hand Claude Code the same rule twice.
  const paths = targets.filter(
    (p) =>
      files[p].readers.some((a) => a !== 'Claude Code') ||
      !targets.some((t) => t !== p && files[t].imported_by.includes(p)),
  )
  const others = agents.filter((a) => !picked.includes(a) && paths.some((p) => files[p].readers.includes(a)))
  const sections = paths.length === 1 ? headings((files[paths[0]].text ?? '').split(/\r?\n/)) : []
  const ready = !disabled && !!text.trim() && paths.length > 0
  function send(adjust = false) {
    if (!ready) return
    const rule = text.trim()
    const edits = paths.map((path) => {
      const before = files[path].text
      const position = sections.find((h) => h.title === heading)?.at.toString() ?? ''
      return { path, before, position, after: insert(before ?? '', rule, position) }
    })
    if (adjust) place({ profile: selected, draft: data.workspace.draft, rule, edits })
    else review({ kind: 'edit', edits })
  }
  return (
    <div
      className={'composer ' + (open ? 'open' : '')}
      ref={ref}
      tabIndex={-1} // WebKit does not focus a clicked button, so the click lands here and ⌘↩ still works
      onKeyDown={(e) => {
        if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
          e.preventDefault()
          if (!e.repeat) send()
        }
      }}
    >
      <textarea
        rows={1}
        placeholder="What should your tools remember?"
        aria-label="New rule"
        value={text}
        onFocus={() => setActive(true)}
        onChange={(e) => {
          setText(e.target.value)
          localStorage.setItem(key, e.target.value)
        }}
        onKeyDown={(e) => {
          if (e.key === 'Escape' && !compact) {
            e.stopPropagation()
            e.currentTarget.blur()
            setActive(false)
          }
        }}
      />
      {open && (
        <>
          <div className="bar wrap chips">
            {visible.map((a) => (
              <button
                key={a}
                className={'chip c' + agents.indexOf(a)}
                title={
                  usable.includes(a)
                    ? destinations[a]
                    : (files[destinations[a]]?.locked ?? 'Its file cannot be read')
                }
                aria-pressed={picked.includes(a)}
                disabled={!usable.includes(a)}
                onClick={() => setChosen(chosen.includes(a) ? chosen.filter((x) => x !== a) : [...chosen, a])}
              >
                <Worker agent={a} size={15} />
                {a}
                {picked.includes(a) && <Check />}
              </button>
            ))}
            {hiddenTools.length > 0 && (
              <Menu className="quiet add-tool-chip" title="Show another tool" label={<Plus />}>
                {hiddenTools.map((a) => (
                  <button
                    key={a}
                    onClick={() => {
                      showTool(a)
                      if (!chosen.includes(a)) setChosen([...chosen, a])
                    }}
                  >
                    <Worker agent={a} size={16} />
                    {a}
                  </button>
                ))}
              </Menu>
            )}
            <button className="quiet" onClick={() => setChosen(picked.length ? [] : usable)}>
              {picked.length ? 'None' : 'All'}
            </button>
          </div>
          <div className="bar">
            {paths.length ? (
              <small className="cut">
                Adds to {paths.map((p) => basename(p)).join(' and ')}
                {named && ' in ' + (profiles.find((p) => p.id === selected)?.name ?? 'the project')}
                {others.length > 0 && ' · also read by ' + others.join(', ')}
              </small>
            ) : (
              <small className="hint">Pick a tool first</small>
            )}
            {sections.length > 0 && (
              <select
                aria-label="Where in the file"
                value={heading}
                onChange={(e) => setHeading(e.target.value)}
              >
                <option value="">At the end</option>
                {[...new Set(sections.map((h) => h.title))].map((title) => (
                  <option key={title} value={title}>
                    {title.replace(/^#+ */, (m) => '\u2003'.repeat(m.trim().length - 1) + 'Under ')}
                  </option>
                ))}
              </select>
            )}
            <i />
            <button
              disabled={!ready}
              className="secondary"
              title="Choose where in each file to place the rule"
              onClick={() => send(true)}
            >
              Place…
            </button>
            <button disabled={!ready} className="primary" onClick={() => send()}>
              Review <kbd>⌘↩</kbd>
              <ArrowUp />
            </button>
          </div>
        </>
      )}
      {!open && (
        <span className="readers" aria-hidden>
          {picked.map((a) => (
            <Worker key={a} agent={a} size={15} />
          ))}
        </span>
      )}
    </div>
  )
}
