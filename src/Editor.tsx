import { useEffect, useRef, useState, useMemo, type ReactNode } from 'react'
import { diffLines } from 'diff'
import { X, ArrowUp, Check, Columns2, Rows2 } from 'lucide-react'
import { agents, Worker, type Agent, type Snapshot, type Edit, type Change, type Request } from './library'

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
    d.querySelector<HTMLInputElement>('input[type=text]')?.select()
    return () => d.close()
  }, [])
  return (
    <dialog
      ref={ref}
      onCancel={(e) => {
        e.preventDefault()
        if (!busy) close()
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
  const [split, setSplit] = useState(innerWidth >= 1150)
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
          const cells = (list: string[], start: number, sign: string) => (
            <div>
              {list.map((line, n) => (
                <div key={n}>
                  <div className={sign === '+' ? 'plus' : sign === '−' ? 'minus' : ''}>
                    <span>
                      {start + n + 1} {sign}
                    </span>
                    {line || ' '}
                  </div>
                </div>
              ))}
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
export function Difference({ change: c }: { change: Change }) {
  return (
    <section className="change">
      <code>{c.path}</code>
      <small>
        {c.readers.join(' · ') || 'No known reader'} · {c.bytes.toLocaleString()} B
      </small>
      {c.conflict && (
        <details className="warn">
          <summary>Both copies changed · show common base</summary>
          <pre>{c.base ?? 'Absent at duplication'}</pre>
        </details>
      )}
      {c.before !== c.after && <Comparison edit={c} />}
      <details open={c.before === c.after || c.resources.length <= 1}>
        <summary>{c.resources.length || 'No'} resource changes</summary>
        {c.resources.map((r) => (
          <code key={r}>{r}</code>
        ))}
      </details>
      {c.supporting.map((edit) => (
        <Resource key={edit.path} edit={edit} />
      ))}
    </section>
  )
}
export function Composer({
  data,
  review,
  agent,
  scope,
  compact,
  disabled,
}: {
  data: Snapshot
  review: (req: Request) => void
  agent: Agent | null
  scope: string
  compact: boolean
  disabled: boolean
}) {
  const { destinations, files } = data.inventory
  const { selected, draft, profiles } = data.workspace
  const key = JSON.stringify(['compose', scope, selected])
  const [text, setText] = useState(() => sessionStorage.getItem(key) ?? '')
  const [chosen, setChosen] = useState<Agent[]>(agent ? [agent] : [])
  useEffect(() => {
    if (agent) setChosen([agent])
  }, [agent])
  const paths = [...new Set(chosen.map((a) => destinations[a]))]
  const enabled = !disabled && text.trim() && paths.length && paths.every((p) => files[p] && !files[p].locked)
  function send() {
    if (!enabled) return
    review({
      kind: 'edit',
      edits: paths.map((path) => {
        const before = files[path].text
        const add =
          (!before || before.endsWith('\n\n') ? '' : before.endsWith('\n') ? '\n' : '\n\n') +
          text.trim() +
          '\n'
        return {
          path,
          before,
          after: (before ?? '') + (before?.includes('\r\n') ? add.replace(/\r?\n/g, '\r\n') : add),
        }
      }),
    })
  }
  return (
    <div className={'composer ' + (compact ? 'full' : '')}>
      <textarea
        placeholder="What should your agents remember?"
        aria-label="New instruction"
        value={text}
        onChange={(e) => {
          setText(e.target.value)
          sessionStorage.setItem(key, e.target.value)
        }}
        onKeyDown={(e) => {
          if ((e.metaKey || e.ctrlKey) && e.key === 'Enter') {
            e.preventDefault()
            send()
          }
        }}
      />
      <div className="bar wrap choices">
        {agents.map((a) => (
          <button
            key={a}
            title={destinations[a]}
            aria-pressed={chosen.includes(a)}
            disabled={!files[destinations[a]] || files[destinations[a]].locked}
            onClick={() => setChosen(chosen.includes(a) ? chosen.filter((x) => x !== a) : [...chosen, a])}
          >
            <Worker agent={a} size={15} />
            {a}
            {chosen.includes(a) && <Check />}
          </button>
        ))}
        <button
          onClick={() =>
            setChosen(
              chosen.length
                ? []
                : agents.filter((a) => files[destinations[a]] && !files[destinations[a]].locked),
            )
          }
        >
          {chosen.length ? 'Clear' : 'All'}
        </button>
      </div>
      <div className="bar">
        <small>
          {draft ? 'Draft in ' : 'Writes to '}
          {profiles.find((p) => p.id === selected)?.name ?? 'project'}
          {paths.length ? ' · ' + paths.length + ' destination' + (paths.length === 1 ? '' : 's') : ''}
        </small>
        <i />
        <button disabled={!enabled} className="primary" onClick={send}>
          Review <ArrowUp />
        </button>
      </div>
    </div>
  )
}
