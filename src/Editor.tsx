import { useEffect, useRef, useState, useMemo, type ReactNode } from 'react'
import { diffLines } from 'diff'
import { X, ArrowUp, Check, Columns2, Rows2 } from 'lucide-react'
import {
  agents,
  basename,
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

/** Headings of a Markdown file, without the # lines inside code blocks. */
function headings(lines: string[]) {
  let fence = ''
  return lines.flatMap((line, at) => {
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
  const from = all.findIndex((h) => h.title === heading)
  let end =
    from < 0
      ? lines.length
      : (all.slice(from + 1).find((h) => h.level <= all[from].level)?.at ?? lines.length)
  const rest = lines.slice(end)
  while (end > 0 && !lines[end - 1].trim()) end--
  const bullet = /^\s*[-*] /
  const gap = !end || (bullet.test(lines[end - 1]) && bullet.test(rule)) ? [] : ['']
  const out = [...lines.slice(0, end), ...gap, ...rule.trim().split('\n'), '', ...rest]
  return out.join(before.includes('\r\n') ? '\r\n' : '\n')
}

export function Composer({
  data,
  review,
  scope,
  compact,
  disabled,
  named,
}: {
  data: Snapshot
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
  const usable = agents.filter((a) => files[destinations[a]] && !files[destinations[a]].locked)
  const picked = chosen.filter((a) => usable.includes(a))
  const targets = [...new Set(picked.map((a) => destinations[a]))]
  // A file that imports another target would hand Claude Code the same rule twice.
  const paths = targets.filter((p) => !targets.some((t) => t !== p && files[t].imported_by.includes(p)))
  const others = agents.filter((a) => !picked.includes(a) && paths.some((p) => files[p].readers.includes(a)))
  const sections = paths.length === 1 ? headings((files[paths[0]].text ?? '').split(/\r?\n/)) : []
  const ready = !disabled && !!text.trim() && paths.length > 0
  function send() {
    if (!ready) return
    review({
      kind: 'edit',
      edits: paths.map((path) => ({
        path,
        before: files[path].text,
        after: insert(files[path].text ?? '', text.trim(), sections.length ? heading : ''),
      })),
    })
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
            {agents.map((a) => (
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
            <button disabled={!ready} className="primary" onClick={send}>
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
