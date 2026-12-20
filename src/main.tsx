import { useCallback, useState, useRef, useEffect } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import { getCurrentWindow } from '@tauri-apps/api/window'
import {
  AlertCircle,
  ArrowLeft,
  ArrowRight,
  Check,
  ChevronRight,
  Copy,
  Ellipsis,
  FolderOpen,
  History,
  LayoutGrid,
  PanelLeft,
  PanelRight,
  Plus,
  RefreshCw,
  Search,
  UserRound,
  X,
  GitCompareArrows,
  SquarePen,
  Network,
} from 'lucide-react'
import { Composer, Comparison, Difference, Modal } from './Editor'
import {
  agents,
  basename,
  icons,
  kinds,
  Readers,
  short,
  when,
  Worker,
  type Agent,
  type Snapshot,
  type Preview,
  type Request,
  type Revision,
} from './library'
import './styles.css'

const win = getCurrentWindow(),
  compact = win.label === 'capture'
const nav = { overview: LayoutGrid, ...icons, history: History }
const labels = { overview: 'Overview', ...kinds, history: 'History', compare: 'Compare' }
type Page = keyof typeof labels
type View = { scope: string; profile: number; page: Page; agent: Agent | null; file: string; query: string }
const first: View = { scope: '', profile: 0, page: 'overview', agent: null, file: '', query: '' }
const toggle = <T,>(arr: T[], val: T) => (arr.includes(val) ? arr.filter((x) => x !== val) : [...arr, val])
const plural = (n: number, s: string) => n + ' ' + s + (n === 1 ? '' : 's')
const size = (n: number) =>
  n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KiB' : (n / 1048576).toFixed(2) + ' MiB'

function App() {
  const [view, setView] = useState(first)
  const { scope, profile, page, agent, file, query } = view
  const [back, setBack] = useState<View[]>([]),
    [forward, setForward] = useState<View[]>([])
  const [data, setData] = useState<Snapshot>(),
    [error, setError] = useState(''),
    [msg, setMsg] = useState('')
  const [left, setLeft] = useState(true),
    [right, setRight] = useState(innerWidth >= 1060)
  const drag = useRef<{ x: number; y: number; path: string; moving: boolean } | null>(null)
  const [dragging, setDragging] = useState(false)
  useEffect(() => {
    const wide = window.matchMedia('(min-width:1060px)')
    const resize = () => setRight(wide.matches)
    wide.addEventListener('change', resize)
    return () => wide.removeEventListener('change', resize)
  }, [])
  const [selected, setSelected] = useState<string[]>([]),
    [revs, setRevs] = useState<Revision[]>([])
  const [tab, setTab] = useState('Source'),
    [focus, setFocus] = useState('')
  const [form, setForm] = useState<Request>(),
    [review, setReview] = useState<{ req: Request; result: Preview; key: string; generation: number }>()
  const [busy, setBusy] = useState(false),
    [reload, setReload] = useState(0),
    [updated, redraw] = useState(0)
  const [visible, setVisible] = useState(!compact)
  const search = useRef<HTMLInputElement>(null),
    seq = useRef(0),
    scroll = useRef<HTMLElement>(null)
  const [style, setStyle] = useState(''),
    [keep, setKeep] = useState(true)
  const [savedScroll] = useState(new Map<string, number>())
  const refresh = useCallback(async () => {
    const n = ++seq.current
    try {
      const d = await invoke<Snapshot>('snapshot', { scope, profile })
      if (seq.current === n) {
        setData(d)
      }
    } catch (e) {
      if (seq.current === n) setError(String(e))
    }
  }, [scope, profile])
  useEffect(() => {
    if (!visible) return
    void refresh()
    const rescan = () => void refresh()
    const t = setInterval(() => {
      if (!document.hidden) rescan()
    }, 12000)
    const stop = listen('saved', rescan)
    window.addEventListener('focus', rescan)
    return () => {
      ++seq.current
      clearInterval(t)
      window.removeEventListener('focus', rescan)
      void stop.then((f) => f())
    }
  }, [refresh, visible])
  useEffect(() => {
    if (!compact) return
    const stop = listen('capture-open', () => {
      setVisible(true)
      void refresh()
      setTimeout(() => document.querySelector('textarea')?.focus(), 90)
    })
    void win.isVisible().then(setVisible)
    return () => {
      void stop.then((f) => f())
    }
  }, [refresh])
  useEffect(() => {
    if (msg) {
      const t = setTimeout(() => setMsg(''), 2900)
      return () => clearTimeout(t)
    }
  }, [msg])
  const scrollKey = JSON.stringify(view)
  function go(change: Partial<View>, travel = 0) {
    const next = { ...view, ...change }
    if (!travel) {
      setBack([...back.slice(-49), view])
      setForward([])
    } else if (travel < 0) {
      setBack(back.slice(0, -1))
      setForward([...forward, view])
    } else {
      setForward(forward.slice(0, -1))
      setBack([...back, view])
    }
    if (scroll.current) savedScroll.set(scrollKey, scroll.current.scrollTop)
    if (next.scope !== scope || next.profile !== profile) {
      ++seq.current
      setData(undefined)
    }
    setView(next)
    setTab('Source')
    setFocus('')
    setSelected([])
    setRevs([])
    setError('')
    setForm(undefined)
  }
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = savedScroll.get(scrollKey) ?? 0
  }, [scrollKey, !!data])
  const reset = (s = '', p = 0) => go({ ...first, scope: s, profile: p })
  const capture = () => invoke('show_capture').catch((e) => setError(String(e)))
  async function project() {
    try {
      const dir = await invoke<string | null>('choose_project')
      if (dir) reset(dir)
    } catch (e) {
      setError(String(e))
    }
  }
  const close = () => {
    setVisible(false)
    void win.hide()
  }
  const w = data?.workspace
  const draftKey = JSON.stringify([scope, w?.selected, file])
  const typed = sessionStorage.getItem(draftKey)
  const current = data?.inventory.files[file]
  const base =
    typed === null
      ? (current?.text ?? null)
      : (JSON.parse(sessionStorage.getItem(draftKey + 'base') ?? 'null') as string | null)
  const text = typed ?? current?.text ?? ''
  const dirty = typed !== null && text !== (base ?? '')
  function discard() {
    sessionStorage.removeItem(draftKey)
    sessionStorage.removeItem(draftKey + 'base')
    redraw(updated + 1)
  }
  async function preview(req: Request, key = '') {
    if (busy || !w) return
    setBusy(true)
    setError('')
    try {
      const result = await invoke<Preview>('preview', {
        req: { profile: w.selected, ...req, scope, generation: w.generation },
      })
      setReview({ req, result, key, generation: w.generation })
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  async function confirm() {
    if (!review || busy || !w) return
    setBusy(true)
    setError('')
    const { req, result, key } = review
    try {
      await invoke('confirm', { token: result.token })
      if (key === 'compose') {
        sessionStorage.removeItem(JSON.stringify(['compose', scope, w.selected]))
        setReload(reload + 1)
      }
      if (key === 'file') discard()
      setReview(undefined)
      setForm(undefined)
      setSelected([])
      setRevs([])
      setStyle('')
      setMsg(
        req.kind === 'duplicate'
          ? 'Snapshot created'
          : result.draft
            ? 'Saved to draft'
            : 'Saved and verified',
      )
      if (req.kind === 'switch' || req.kind === 'undo') {
        reset(scope, req.kind === 'undo' && w.draft ? w.selected : 0)
        await refresh()
      } else if (req.kind === 'duplicate') {
        const latest = await invoke<Snapshot>('snapshot', { scope, profile: 0 })
        reset(scope, latest.workspace.profiles.at(-1)!.id)
      } else await refresh()
      if (compact) close()
    } catch (e) {
      setError(String(e))
      await refresh()
    } finally {
      setBusy(false)
    }
  }
  async function manage(req: Request) {
    try {
      await invoke('manage', { req: { scope, profile: w?.selected, generation: w?.generation, ...req } })
      setForm(undefined)
      setError('')
      if (req.kind === 'archive' && req.profile === w?.selected) reset(scope)
      else await refresh()
    } catch (e) {
      setError(String(e))
    }
  }
  function saveFile() {
    if (!current || current.locked || !dirty) return
    void preview(
      {
        kind: 'edit',
        edits: [
          { path: file, before: base, after: base?.includes('\r\n') ? text.replace(/\r?\n/g, '\r\n') : text },
        ],
      },
      'file',
    )
  }
  useEffect(() => {
    const keys = (e: KeyboardEvent) => {
      if (review || form) return
      if (e.key === 'Escape') {
        if (compact) close()
        else if (right && innerWidth < 1060) setRight(false)
        else if (query) setView({ ...view, query: '' })
        else if (file) go({ file: '' })
        else if (agent) go({ agent: null })
        else if (page !== 'overview') go({ page: 'overview' })
      }
      if (e.metaKey || e.ctrlKey) {
        if (e.shiftKey && e.code === 'Space') {
          e.preventDefault()
          void capture()
        }
        if (e.key === 'k') {
          e.preventDefault()
          setLeft(true)
          setTimeout(() => search.current?.select(), 20)
        }
        if (e.key === 'n' && !compact) {
          e.preventDefault()
          void capture()
        }
        if (file && (e.key === 'Enter' || e.key === 's')) {
          e.preventDefault()
          saveFile()
        }
      }
    }
    window.addEventListener('keydown', keys)
    return () => window.removeEventListener('keydown', keys)
  })
  if (!data || !w)
    return (
      <div className="loading">
        {error || 'Opening Relay…'}
        {error && <button onClick={() => reset()}>Open Personal</button>}
      </div>
    )
  const { files, routes, alerts, styles } = data.inventory
  const entries = Object.entries(files)
  const person = w.profiles.find((p) => p.id === w.selected)
  const prefix = person?.name ?? 'Project files'
  const display = (p: string) => short(p, data, scope)
  const q = query.toLowerCase().trim()
  const shown = entries
    .filter(
      ([p, v]) =>
        (!agent || v.readers.includes(agent)) &&
        (!q
          ? page === 'overview' || page === v.kind
          : [p, v.name, v.description, v.text, v.warning, ...v.aliases, ...v.readers]
              .join(' ')
              .toLowerCase()
              .includes(q)),
    )
    .sort(
      (a, b) =>
        Number(!!b[1].text) - Number(!!a[1].text) ||
        a[1].kind.localeCompare(b[1].kind) ||
        a[1].name.localeCompare(b[1].name),
    )
  const chosen = file || focus || shown[0]?.[0]
  const item = files[chosen]
  const skills = entries.filter(([, v]) => v.kind === 'skill')
  const add = (p: string) => setSelected(toggle(selected, p))
  const open = (p: string) => go({ file: p })
  const filter = (a: Agent) => go({ file: '', page: 'overview', agent: a === agent ? null : a })
  const copy = (paths: string[], target?: Agent, p?: number) => {
    setForm({ kind: 'copy', source: w.selected, paths, agent: target ?? 'Codex', profile: p ?? w.selected })
    setError('')
  }
  function endDrag(e: React.PointerEvent) {
    const from = drag.current
    if (!from || (!from.moving && Math.hypot(e.clientX - from.x, e.clientY - from.y) <= 5)) return
    from.moving = true
    setDragging(false)
    const target = document
      .elementFromPoint(e.clientX, e.clientY)
      ?.closest<HTMLElement>('[data-agent],[data-profile]')
    if (!target) return
    const id = target.dataset.profile
    copy(
      selected.includes(from.path) ? selected : [from.path],
      target.dataset.agent as Agent | undefined,
      id ? Number(id) : undefined,
    )
  }
  async function restore(rows: Revision[]) {
    try {
      const edits = await Promise.all(
        rows.map(async (r) => ({
          path: r.path,
          before: files[r.path]?.text ?? null,
          restore: r.id,
          after: await invoke<string | null>('revision', {
            id: r.id,
            scope: w!.draft ? 'draft/' + w!.selected : scope,
            path: r.path,
          }),
        })),
      )
      void preview({ kind: 'restore', edits })
    } catch (e) {
      setError(String(e))
    }
  }
  const err = error && (
    <div role="alert" className="error bar">
      <span>{error}</span>
      <i />
      <button onClick={() => setError('')}>
        <X />
      </button>
    </div>
  )
  const composer = (
    <Composer
      key={JSON.stringify([scope, w.selected, reload])}
      scope={scope}
      agent={agent}
      compact={compact}
      data={data}
      disabled={busy || !!w.recovery}
      review={(req) => preview(req, 'compose')}
    />
  )
  const history = (
    <>
      {!file && w.groups.length > 0 && (
        <details open>
          <summary>Operations · {w.groups.length}</summary>
          {w.groups.map((g) => (
            <div key={g.id} className="bar row">
              <History />
              <b>{g.label}</b>
              <i />
              <small>{when(g.time)}</small>
              <button onClick={() => preview({ kind: 'undo', id: g.id })}>Review undo</button>
            </div>
          ))}
        </details>
      )}
      <div className="bar">
        <h3>File revisions</h3>
        <i />
        {!!revs.length && (
          <button className="primary" onClick={() => restore(revs)}>
            Restore {revs.length} selected
          </button>
        )}
      </div>
      {data.history
        .filter((r) => !file || r.path === file)
        .map((r) => (
          <div className="row bar" key={r.id}>
            <input
              type="checkbox"
              aria-label={'Select revision ' + r.id}
              checked={revs.some((x) => x.id === r.id)}
              onChange={() =>
                setRevs(
                  revs.some((x) => x.id === r.id)
                    ? revs.filter((x) => x.id !== r.id)
                    : [...revs.filter((x) => x.path !== r.path), r],
                )
              }
            />
            <button className="grow" onClick={() => restore([r])}>
              <span className="stack">
                <b>
                  {basename(r.path)} · {r.source}
                  {r.profile && ' · ' + r.profile}
                  {r.deleted ? ' · absent' : ''}
                </b>
                <small>{display(r.path)}</small>
              </span>
              <i />
              <small title={new Date(r.time * 1000).toLocaleString()}>{when(r.time)}</small>
              <ChevronRight />
            </button>
          </div>
        ))}
      {!data.history.some((r) => !file || r.path === file) && <p>No revisions recorded here yet.</p>}
    </>
  )
  const change = w.changes.find((c) => c.path === file || c.path + '/SKILL.md' === file)
  const editor = current && (
    <>
      <div className="bar">
        <button title="Back to files" onClick={() => go({ file: '' })}>
          <ArrowLeft />
        </button>
        <h1>{current.name}</h1>
        <i />
        <button
          onClick={async () => {
            try {
              await navigator.clipboard.writeText(text)
              setMsg('Copied')
            } catch {
              document.querySelector('textarea')?.select()
            }
          }}
        >
          <Copy />
          Copy
        </button>
        {current.kind === 'skill' ? (
          <button className="primary" onClick={() => copy([file])}>
            Copy to…
          </button>
        ) : (
          !current.locked && (
            <button className="primary" disabled={!dirty || busy} onClick={saveFile}>
              Review ⌘↩
            </button>
          )
        )}
      </div>
      <code>{display(file)}</code>
      <div className="tabs">
        {['Source', 'Diff', 'History'].map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
        <i />
        {dirty && <button onClick={discard}>Discard edits</button>}
      </div>
      {dirty && base !== current.text && (
        <div className="warn">
          The saved copy changed. Compare both versions in Diff before continuing.{' '}
          <button
            onClick={() => {
              sessionStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
              redraw(updated + 1)
            }}
          >
            Use latest as base
          </button>
        </div>
      )}
      {current.warning && <p className="warn">{current.warning}</p>}
      <textarea
        hidden={tab !== 'Source'}
        spellCheck={false}
        aria-label="File source"
        className="source"
        value={text}
        readOnly={current.locked}
        placeholder="Write an instruction…"
        onChange={(e) => {
          if (typed === null) sessionStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
          sessionStorage.setItem(draftKey, e.target.value)
          redraw(updated + 1)
        }}
      />
      {tab === 'Diff' &&
        (dirty ? (
          <Comparison edit={{ path: file, before: current.text, after: text }} />
        ) : change ? (
          <Difference change={change} />
        ) : (
          <p>No differences. Edit the source or select a revision in History.</p>
        ))}
      {tab === 'History' && history}
    </>
  )
  const compare = (
    <>
      <div className="bar wrap">
        <h1>{prefix}</h1>
        <small>vs {scope ? 'project' : w.active_name}</small>
        <i />
        {!scope && (
          <button className="primary" onClick={() => preview({ kind: 'switch' })}>
            Try profile
          </button>
        )}
      </div>
      <div className="bar wrap">
        <button onClick={() => setSelected(selected.length ? [] : w.changes.map((c) => c.path))}>
          {selected.length ? 'Clear' : 'Select all'}
        </button>
        <small>{selected.length} selected</small>
        <i />
        <button disabled={!selected.length} onClick={() => preview({ kind: 'import', paths: selected })}>
          Use disk in draft
        </button>
        <button
          disabled={!selected.length}
          className="secondary"
          onClick={() => preview({ kind: 'promote', paths: selected })}
        >
          {scope ? 'Restore' : 'Promote'} selected
        </button>
      </div>
      {!w.changes.length && <p>This snapshot matches the managed files on disk.</p>}
      {w.changes.map((c) => (
        <div key={c.path}>
          <label>
            <input type="checkbox" checked={selected.includes(c.path)} onChange={() => add(c.path)} />
            {basename(c.path)}
          </label>
          <Difference change={c} />
        </div>
      ))}
    </>
  )

  const list = (
    <>
      <div className="bar wrap">
        <h1>{q ? 'Search results' : (agent ?? labels[page])}</h1>
        <small>{plural(shown.length, 'file')}</small>
        <i />
        {page === 'style' && (
          <button className="secondary" onClick={() => setForm({ kind: 'style' })}>
            <Plus />
            New style
          </button>
        )}
        {w.draft && (
          <button className="secondary" onClick={() => go({ page: 'compare', query: '', agent: null })}>
            <GitCompareArrows />
            Compare · {w.changes.length}
          </button>
        )}
        {selected.length > 0 && (
          <button className="primary" onClick={() => copy(selected)}>
            Copy {selected.length} to…
          </button>
        )}
      </div>
      <div className="filters">
        {agents.map((a) => (
          <button
            key={a}
            aria-pressed={a === agent}
            data-agent={a}
            onClick={() => go({ agent: a === agent ? null : a })}
          >
            <Worker agent={a} />
            {a}
            <small>{entries.filter(([, v]) => v.readers.includes(a)).length}</small>
          </button>
        ))}
      </div>
      {(alerts.length > 0 || shown.some(([, v]) => v.warning)) && (
        <details className="issues">
          <summary>
            Review {alerts.length + shown.filter(([, v]) => v.warning).length} discovery notes
          </summary>
          {alerts.map((a) => (
            <code key={a}>{a}</code>
          ))}
          {shown
            .filter(([, v]) => v.warning)
            .map(([p, v]) => (
              <button key={p} onClick={() => open(p)}>
                {display(p)} · {v.warning}
              </button>
            ))}
          <button onClick={() => refresh()}>
            <RefreshCw />
            Rescan
          </button>
        </details>
      )}
      <div className="bar columns">
        <small>File</small>
        <i />
        <small>Readers</small>
        <small>Modified</small>
      </div>
      <div className="rows">
        {shown.map(([p, v], index) => {
          const Icon = icons[v.kind]
          return (
            <div
              key={p}
              className={'row bar ' + (chosen === p ? 'on' : '')}
              data-skill={v.kind === 'skill' || undefined}
              onClick={() => setFocus(p)}
            >
              {v.kind === 'skill' ? (
                <input
                  aria-label={'Select ' + v.name}
                  type="checkbox"
                  checked={selected.includes(p)}
                  onChange={() => add(p)}
                />
              ) : (
                <Icon />
              )}
              <button
                className="grow entry"
                onFocus={() => setFocus(p)}
                onPointerDown={(e) => {
                  drag.current = null
                  if (v.kind !== 'skill' || e.button !== 0) return
                  drag.current = { x: e.clientX, y: e.clientY, path: p, moving: false }
                  e.currentTarget.setPointerCapture(e.pointerId)
                }}
                onPointerMove={(e) => {
                  const from = drag.current
                  if (
                    from &&
                    e.currentTarget.hasPointerCapture(e.pointerId) &&
                    !from.moving &&
                    Math.hypot(e.clientX - from.x, e.clientY - from.y) > 5
                  ) {
                    from.moving = true
                    setDragging(true)
                  }
                }}
                onPointerUp={endDrag}
                onPointerCancel={() => {
                  drag.current = null
                  setDragging(false)
                }}
                onClick={() => {
                  if (!drag.current?.moving) open(p)
                  drag.current = null
                }}
                onKeyDown={(e) => {
                  if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
                    e.preventDefault()
                    document
                      .querySelectorAll<HTMLButtonElement>('.entry')
                      [index + (e.key === 'ArrowDown' ? 1 : -1)]?.focus()
                  }
                  if (e.key === ' ') {
                    e.preventDefault()
                    if (v.kind === 'skill') add(p)
                    else setFocus(p)
                  }
                }}
              >
                <span className="stack">
                  <b>
                    {v.name}
                    {v.warning && <AlertCircle className="warn" />}
                  </b>
                  <small title={p}>{display(v.path)}</small>
                </span>
                <i />
                <Readers list={v.readers} />
                <time>{v.modified ? when(v.modified) : v.text === null ? 'New' : 'Draft'}</time>
              </button>
            </div>
          )
        })}
        {!shown.length && (
          <p>
            {q
              ? 'No matching files.'
              : page === 'skill'
                ? 'No SKILL.md files found in this scope.'
                : page === 'style'
                  ? 'Create an output style for Claude Code.'
                  : 'No files in this view.'}
          </p>
        )}
      </div>
    </>
  )
  const inspector = (
    <aside className="inspector">
      <div className="bar">
        <h2>Inspector</h2>
        <i />
        <button aria-label="Close inspector" onClick={() => setRight(false)}>
          <X />
        </button>
      </div>
      {item ? (
        <>
          <div>
            <h3>{kinds[item.kind]}</h3>
            <b>{item.name}</b>
            <p>{item.description}</p>
          </div>
          <div>
            <h3>Resolved location</h3>
            <code title={chosen}>{display(chosen)}</code>
            <button
              onClick={() =>
                navigator.clipboard
                  .writeText(chosen)
                  .then(() => setMsg('Path copied'))
                  .catch(() => setError('Select the path and press ⌘C.'))
              }
            >
              <Copy />
              Copy path
            </button>
          </div>
          <div>
            <h3>Likely readers</h3>
            {item.readers.map((a) => (
              <details key={a} open={a === agent}>
                <summary>
                  <Worker agent={a} size={16} /> {a}
                </summary>
                {[item.path, ...item.aliases]
                  .filter((p) => routes[p]?.includes(a))
                  .map((p) => (
                    <code key={p}>{p === chosen ? chosen : display(p) + ' → ' + display(chosen)}</code>
                  ))}
                <button onClick={() => filter(a)}>
                  Filter files <ArrowRight />
                </button>
              </details>
            ))}
            {!item.readers.length && <p>No current readers</p>}
          </div>
          {item.warning && (
            <div className="warn">
              {item.warning}
              <button onClick={() => refresh()}>Rescan</button>
            </div>
          )}
          <details>
            <summary>
              <Network /> Relationships
            </summary>
            {[item.path, ...item.aliases].map((p) => (
              <div key={p}>
                <small>{routes[p]?.join(' · ')}</small>
                <code>{p}</code>
              </div>
            ))}
            <p>Paths are observed locally. Readers depend on the client and session.</p>
          </details>
          {item.kind === 'skill' && (
            <button className="secondary" onClick={() => copy([chosen])}>
              <Copy /> Copy to…
            </button>
          )}
          {!file && (
            <button className="secondary" onClick={() => open(chosen)}>
              Open source <ArrowRight />
            </button>
          )}
        </>
      ) : (
        <p>Select a file to trace its readers.</p>
      )}
    </aside>
  )
  const duplicate = () => {
    setError('')
    setForm({ kind: 'duplicate', name: scope ? 'Checkpoint' : 'Experimental', paths: [] })
  }
  const profileRows = w.profiles
    .filter((p) => !p.archived)
    .map((p) => (
      <div className={'bar navrow ' + (w.selected === p.id ? 'on' : '')} key={p.id} data-profile={p.id}>
        <button className="grow" onClick={() => reset(scope, p.id)}>
          <span className="letter">{p.name[0]}</span>
          <span className="cut">{p.name}</span>
          <i />
          <small className={p.id === w.active ? 'good' : ''}>
            {p.id === w.active ? 'Active' : scope ? 'Saved' : 'Draft'}
          </small>
        </button>
        <button
          aria-label={'Manage ' + p.name}
          onClick={() => setForm({ kind: 'rename', name: p.name, profile: p.id })}
        >
          <Ellipsis />
        </button>
      </div>
    ))
  const navigation = (
    <>
      <button title="Toggle sidebar" onClick={() => setLeft(!left)}>
        <PanelLeft />
      </button>
      {left && <strong data-tauri-drag-region>Relay</strong>}
      <button title="Back" disabled={!back.length} onClick={() => go(back.at(-1)!, -1)}>
        <ArrowLeft />
      </button>
      <button title="Forward" disabled={!forward.length} onClick={() => go(forward.at(-1)!, 1)}>
        <ArrowRight />
      </button>
    </>
  )
  const sidebar = (
    <aside className="side">
      <div className="brand bar" data-tauri-drag-region>
        {navigation}
        <i data-tauri-drag-region />
      </div>
      <div className="search bar">
        <Search />
        <input
          placeholder="Search"
          value={query}
          ref={search}
          onChange={(e) => {
            setView({ ...view, file: '', page: 'overview', agent: null, query: e.target.value })
            setFocus('')
            setSelected([])
          }}
        />
        {query ? (
          <button onClick={() => setView({ ...view, query: '' })}>
            <X />
          </button>
        ) : (
          <small>⌘K</small>
        )}
      </div>
      <nav>
        {(Object.keys(nav) as (keyof typeof nav)[]).map((k) => {
          const Icon = nav[k]
          return (
            <button
              key={k}
              aria-pressed={page === k && !query}
              onClick={() => go({ page: k, query: '', agent: null, file: '' })}
            >
              <Icon />
              {labels[k]}
              <i />
              <small>
                {k === 'overview'
                  ? entries.length
                  : k === 'history'
                    ? data.history.length
                    : entries.filter(([, v]) => v.kind === k).length}
              </small>
            </button>
          )
        })}
      </nav>
      <div className="bar sectiontitle">
        {scope ? 'Snapshots' : 'Profiles'}
        <i />
        <button title="Duplicate profile" aria-label="Duplicate profile" onClick={duplicate}>
          <Plus />
        </button>
      </div>
      {scope && (
        <button aria-pressed={!w.draft} onClick={() => reset(scope)}>
          Project files
        </button>
      )}
      {profileRows}
      {w.draft && (
        <button
          onClick={() => go({ file: '', query: '', page: 'compare', agent: null })}
          aria-pressed={page === 'compare'}
        >
          <GitCompareArrows />
          Compare
          <i />
          {w.changes.length}
        </button>
      )}
      {w.profiles.some((p) => p.archived) && (
        <details>
          <summary>Archived</summary>
          {w.profiles
            .filter((p) => p.archived)
            .map((p) => (
              <button key={p.id} onClick={() => manage({ kind: 'restore profile', profile: p.id })}>
                Restore {p.name}
              </button>
            ))}
        </details>
      )}
      <div className="bar sectiontitle">Locations</div>
      <button aria-current={!scope ? 'location' : undefined} onClick={() => reset()}>
        <UserRound />
        Personal
      </button>
      {data.recent.map((p) => (
        <button
          key={p}
          title={p}
          aria-current={p === scope ? 'location' : undefined}
          onClick={() => reset(p)}
        >
          <FolderOpen />
          <span className="cut">{basename(p)}</span>
        </button>
      ))}
      <button onClick={project}>
        <FolderOpen />
        Open project…
      </button>
      <i />
      <button className="shortcut" onClick={capture}>
        <SquarePen />
        Quick capture
        <i />
        <small>{data.shortcut ? '⇧⌘Space' : '⌘N'}</small>
      </button>
    </aside>
  )
  const result = review?.result
  const modal =
    review && result ? (
      <Modal
        busy={busy}
        title={
          review.req.kind === 'duplicate'
            ? 'Snapshot coverage'
            : review.req.kind === 'switch'
              ? 'Review profile switch'
              : 'Review changes'
        }
        close={() => {
          setReview(undefined)
          setError('')
        }}
      >
        <div className="flow">
          <b>
            {plural(result.changes.length, 'destination')} ·{' '}
            {size(result.changes.reduce((n, c) => n + c.bytes, 0))}
          </b>
          <p>
            {review.req.kind === 'duplicate'
              ? 'Save ' + review.req.name + ' in Relay only.'
              : result.draft
                ? 'Draft in ' +
                  w.profiles.find((p) => p.id === result.draft)?.name +
                  ' · no harness files will change.'
                : 'Writes to ' +
                  (scope || (review.req.kind === 'switch' ? prefix : w.active_name)) +
                  ' · Relay backs up the previous contents. Start fresh sessions to load changes.'}
          </p>
          {w.generation !== review.generation && (
            <p className="warn">Another window saved changes. Go back and review again.</p>
          )}
          {result.notes.some((n) => n.startsWith('Already available')) && review.req.paths?.length === 1 && (
            <button
              className="secondary"
              onClick={() => {
                setReview(undefined)
                setForm(undefined)
                open(review.req.paths![0])
              }}
            >
              Open source
            </button>
          )}
          {result.notes.map((n, i) => (
            <p key={i} className={/Blocked|Unresolved|Shared/.test(n) ? 'warn' : ''}>
              {n}
            </p>
          ))}
          {result.changes.map((c) =>
            review.req.kind === 'duplicate' ? (
              <code key={c.path}>
                {display(c.path)} · {c.bytes ? c.bytes + ' B' : 'empty or absent'}
              </code>
            ) : (
              <Difference key={c.path} change={c} />
            ),
          )}
          {result.changes.some((c) => c.conflict) && (
            <button
              className="secondary"
              onClick={() => preview({ ...review.req, replace: !review.req.replace }, review.key)}
            >
              {review.req.replace
                ? '✓ Replacement acknowledged'
                : 'Resolve conflicts using the After versions'}
            </button>
          )}
          {!result.changes.length && result.blocked && !result.notes.length && <p>Nothing to change.</p>}
        </div>
        {err}
        <footer>
          <button
            disabled={busy}
            onClick={() => {
              setReview(undefined)
              setError('')
            }}
          >
            Back
          </button>
          <i />
          <button
            className="primary"
            disabled={busy || result.blocked || w.generation !== review.generation}
            onClick={confirm}
          >
            <Check />
            {busy
              ? 'Saving…'
              : review.req.kind === 'duplicate'
                ? 'Create snapshot'
                : review.req.kind === 'switch'
                  ? 'Activate ' + prefix
                  : result.draft
                    ? 'Save draft'
                    : 'Apply changes'}
          </button>
        </footer>
      </Modal>
    ) : form ? (
      <Modal
        title={
          (
            {
              duplicate: scope ? 'New snapshot' : 'Duplicate profile',
              rename: 'Manage profile',
              style: 'New output style',
              copy: 'Copy to…',
            } as Record<string, string>
          )[form.kind]
        }
        close={() => {
          setForm(undefined)
          setError('')
        }}
      >
        <div className="flow">
          {form.kind === 'copy' && (
            <>
              <b>
                {plural(form.paths!.length, 'skill')} · {size(w.storage)} used locally
              </b>
              <label>
                Harness{' '}
                <select
                  value={form.agent}
                  onChange={(e) => setForm({ ...form, agent: e.target.value as Agent, link: false })}
                >
                  {agents.map((a) => (
                    <option key={a}>{a}</option>
                  ))}
                </select>
              </label>
              <label>
                Destination{' '}
                <select
                  value={form.profile}
                  onChange={(e) => setForm({ ...form, profile: Number(e.target.value), link: false })}
                >
                  {scope && <option value={0}>Project files</option>}
                  {w.profiles
                    .filter((p) => !p.archived)
                    .map((p) => (
                      <option value={p.id} key={p.id}>
                        {p.name}
                        {p.id === w.active ? ' · active' : ' · draft'}
                      </option>
                    ))}
                </select>
              </label>
              <label>
                <input
                  type="checkbox"
                  checked={!!form.replace}
                  onChange={(e) => setForm({ ...form, replace: e.target.checked })}
                />{' '}
                Review replacement of existing skills
              </label>
              {!w.draft && form.agent === 'Codex' && (!form.profile || form.profile === w.active) && (
                <label>
                  <input
                    type="checkbox"
                    checked={!!form.link}
                    onChange={(e) => setForm({ ...form, link: e.target.checked })}
                  />{' '}
                  Share by link instead of copying
                </label>
              )}
            </>
          )}
          {form.kind !== 'copy' || form.paths?.length === 1 ? (
            <input
              type="text"
              placeholder={
                form.kind === 'copy'
                  ? 'New skill name (optional)'
                  : form.kind === 'style'
                    ? 'Style name'
                    : 'Profile name'
              }
              value={form.name ?? ''}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
            />
          ) : null}
          {form.kind === 'style' && (
            <>
              <textarea
                value={style}
                onChange={(e) => setStyle(e.target.value)}
                placeholder="How should Claude respond?"
              />
              <label>
                <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Keep
                Claude’s coding instructions
              </label>
            </>
          )}
          {form.kind === 'duplicate' && (
            <>
              <p>
                Includes managed instructions, rules and output styles in {prefix}. Choose any additional
                owned skills below. Links stay shared.
              </p>
              {skills.map(([p, v]) => (
                <label key={p} title={p}>
                  <input
                    type="checkbox"
                    disabled={v.path !== p || !!v.aliases.length}
                    checked={form.paths?.includes(p)}
                    onChange={() => setForm({ ...form, paths: toggle(form.paths!, p) })}
                  />
                  {v.name}{' '}
                  <small>{v.path !== p || v.aliases.length ? 'Shared · excluded' : display(p)}</small>
                </label>
              ))}
            </>
          )}
          {form.kind !== 'rename' && (
            <small>
              Local storage · {size(w.storage)} used · unencrypted. Review bundle contents before importing.
            </small>
          )}
        </div>
        {err}
        <footer>
          {form.kind === 'rename' && form.profile !== w.active && (
            <button onClick={() => manage({ ...form, kind: 'archive' })}>Archive</button>
          )}
          <i />
          <button
            className="primary"
            disabled={busy || (form.kind !== 'copy' && !form.name?.trim())}
            onClick={() => {
              if (form.kind === 'rename') void manage(form)
              else if (form.kind === 'style') {
                const name = form.name!.trim(),
                  slug = name
                    .toLowerCase()
                    .replace(/[^a-z0-9]+/g, '-')
                    .replace(/^-|-$/g, '')
                if (!slug || !style.trim()) {
                  setError('Enter a style name and instructions.')
                  return
                }
                void preview({
                  kind: 'edit',
                  edits: [
                    {
                      path: styles + '/' + slug + '.md',
                      before: null,
                      after:
                        '---\nname: ' +
                        JSON.stringify(name) +
                        '\nkeep-coding-instructions: ' +
                        keep +
                        '\n---\n\n' +
                        style.trim() +
                        '\n',
                    },
                  ],
                })
              } else void preview(form)
            }}
          >
            {form.kind === 'rename' ? 'Save name' : 'Review'}
          </button>
        </footer>
      </Modal>
    ) : null
  const recovery = w.recovery && (
    <div className="error">
      <b>Interrupted operation · writes paused</b>
      <pre>{w.recovery}</pre>Retry restores recognized changes. Keep external preserves unfamiliar files and
      rolls back the rest.<button onClick={() => manage({ kind: 'retry' })}>Retry</button>
      <button onClick={() => manage({ kind: 'keep external' })}>Keep external</button>
    </div>
  )
  if (compact)
    return (
      <div className="capture">
        <div className="bar" data-tauri-drag-region>
          <h2 data-tauri-drag-region>Quick capture</h2>
          <i data-tauri-drag-region />
          <select value={scope} onChange={(e) => reset(e.target.value)}>
            <option value="">Personal</option>
            {data.recent.map((p) => (
              <option key={p} value={p}>
                {basename(p)}
              </option>
            ))}
          </select>
          <button title="Open project" onClick={project}>
            <FolderOpen />
          </button>
          <select value={w.selected} onChange={(e) => reset(scope, Number(e.target.value))}>
            {scope && <option value={0}>Project files</option>}
            {w.profiles
              .filter((p) => !p.archived)
              .map((p) => (
                <option key={p.id} value={p.id}>
                  {p.name}
                </option>
              ))}
          </select>
        </div>
        {!modal && err}
        {recovery}
        {composer}
        {modal}
      </div>
    )
  return (
    <div className={dragging ? 'shell dragging' : 'shell'}>
      {left && sidebar}
      <main>
        <header data-tauri-drag-region className={'bar ' + (!left ? 'inset' : '')}>
          {!left && navigation}
          <span className="cut">{basename(scope) || 'Personal'}</span>
          <span className="slash">/</span>
          <span className="cut">{prefix}</span>
          {(file || q || page !== 'overview' || agent) && (
            <>
              <span className="slash">/</span>
              <b className="cut">
                {file ? basename(file) : q ? 'Search' : page === 'overview' ? agent : labels[page]}
              </b>
            </>
          )}
          <i data-tauri-drag-region />
          {(w.draft || scope || !left) && <small className="good cut">{w.active_name} · Active</small>}
          {!left && (
            <button
              title="Search"
              onClick={() => {
                setLeft(true)
                setTimeout(() => search.current?.select(), 30)
              }}
            >
              <Search />
            </button>
          )}
          <button
            title="Refresh"
            onClick={() => {
              setError('')
              void refresh()
            }}
          >
            <RefreshCw />
          </button>
          <button title="Inspector" aria-pressed={right} onClick={() => setRight(!right)}>
            <PanelRight />
          </button>
        </header>
        {!modal && err}
        {recovery}
        <div className="work">
          <div className="center">
            <article ref={scroll}>
              {file
                ? editor || <p>This file is no longer available.</p>
                : page === 'history'
                  ? history
                  : page === 'compare'
                    ? compare
                    : list}
            </article>
            {!file && page !== 'history' && page !== 'compare' && composer}
          </div>
          {right && inspector}
        </div>
      </main>
      {modal}
      {msg && (
        <div className="toast">
          <Check />
          {msg}
        </div>
      )}
    </div>
  )
}
createRoot(document.getElementById('root')!).render(<App />)
