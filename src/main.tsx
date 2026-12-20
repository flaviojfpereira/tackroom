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
  FolderSearch,
  GitCompareArrows,
  History,
  LayoutGrid,
  Lock,
  PanelLeft,
  PanelRight,
  Plus,
  RefreshCw,
  Search,
  SquarePen,
  UserRound,
  X,
} from 'lucide-react'
import { Composer, Comparison, Difference, Modal } from './Editor'
import { Home, Saves } from './Home'
import {
  agents,
  basename,
  icons,
  kinds,
  Menu,
  plural,
  Readers,
  short,
  when,
  Worker,
  type Agent,
  type Item,
  type Preview,
  type Request,
  type Revision,
  type Snapshot,
} from './library'
import './styles.css'

const win = getCurrentWindow(),
  compact = win.label === 'capture'
const nav = { overview: LayoutGrid, ...icons, history: History }
const labels = { overview: 'Overview', ...kinds, history: 'History', compare: 'Differences' }
type Page = keyof typeof labels
type View = { scope: string; profile: number; page: Page; agent: Agent | null; file: string; query: string }
const first: View = { scope: '', profile: 0, page: 'overview', agent: null, file: '', query: '' }
const toggle = <T,>(arr: T[], val: T) => (arr.includes(val) ? arr.filter((x) => x !== val) : [...arr, val])
const size = (n: number) =>
  n < 1024 ? n + ' B' : n < 1048576 ? (n / 1024).toFixed(1) + ' KB' : (n / 1048576).toFixed(1) + ' MB'
const sources: Record<string, string> = {
  Initial: 'First seen',
  External: 'Changed in another app',
  Restored: 'Restored',
}
type Toast = { text: string; readers?: Agent[]; undo?: number }

function App() {
  const [view, setView] = useState(first)
  const { scope, profile, page, agent, file, query } = view
  const [back, setBack] = useState<View[]>([]),
    [forward, setForward] = useState<View[]>([])
  const [data, setData] = useState<Snapshot>(),
    [error, setError] = useState(''),
    [toast, setToast] = useState<Toast>()
  const [left, setLeft] = useState(true),
    [right, setRight] = useState(() => localStorage.getItem('details') === 'open')
  useEffect(() => localStorage.setItem('details', right ? 'open' : 'closed'), [right])
  const drag = useRef<{ x: number; y: number; path: string; moving: boolean } | null>(null)
  const [dragging, setDragging] = useState(false)
  const [selected, setSelected] = useState<string[]>([]),
    [revs, setRevs] = useState<Revision[]>([])
  const [tab, setTab] = useState('Text'),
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
  const [name, setName] = useState(''),
    [style, setStyle] = useState(''),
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
    if (!toast) return
    const t = setTimeout(() => setToast(undefined), toast.undo ? 7000 : 3000)
    return () => clearTimeout(t)
  }, [toast])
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
      setToast(undefined)
    }
    setView(next)
    setTab('Text')
    setFocus('')
    setSelected([])
    setRevs([])
    setError('')
    setForm(undefined)
  }
  useEffect(() => {
    if (scroll.current) scroll.current.scrollTop = savedScroll.get(scrollKey) ?? 0
  }, [scrollKey, !!data])
  useEffect(() => {
    const area = document.querySelector<HTMLTextAreaElement>('.source')
    const q = query.trim().toLowerCase()
    const at = area && q ? area.value.toLowerCase().indexOf(q) : -1
    if (!area || at < 0) return
    const ruler = area.cloneNode() as HTMLTextAreaElement
    ruler.value = area.value.slice(0, at)
    ruler.className = 'source ruler'
    area.after(ruler)
    area.focus()
    area.setSelectionRange(at, at + q.length)
    area.scrollTop = ruler.scrollHeight - area.clientHeight / 2
    ruler.remove()
  }, [file, !!data])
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
  const person = w?.profiles.find((p) => p.id === w.selected)
  const draftKey = JSON.stringify([scope, w?.selected, file])
  const typed = localStorage.getItem(draftKey)
  const current = data?.inventory.files[file]
  const base =
    typed === null
      ? (current?.text ?? null)
      : (JSON.parse(localStorage.getItem(draftKey + 'base') ?? 'null') as string | null)
  const text = typed ?? current?.text ?? ''
  const dirty = typed !== null && text !== (base ?? '')
  function discard() {
    localStorage.removeItem(draftKey)
    localStorage.removeItem(draftKey + 'base')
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
      setName(req.name ?? '')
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
      const undo = await invoke<number>('confirm', { token: result.token })
      if (key === 'compose') {
        localStorage.removeItem(JSON.stringify(['compose', scope, w.selected, compact]))
        setReload(reload + 1)
      }
      if (key === 'file') discard()
      setReview(undefined)
      setForm(undefined)
      setSelected([])
      setRevs([])
      setStyle('')
      if (req.kind === 'switch' || req.kind === 'undo') {
        reset(scope, req.kind === 'undo' && w.draft ? w.selected : 0)
        await refresh()
      } else if (req.kind === 'duplicate') {
        const latest = await invoke<Snapshot>('snapshot', { scope, profile: 0 })
        reset(scope, latest.workspace.profiles.at(-1)!.id)
      } else await refresh()
      setToast({
        text:
          req.kind === 'duplicate'
            ? 'Saved ' + req.name
            : req.kind === 'undo'
              ? 'Undone'
              : result.draft
                ? 'Saved in ' + person?.name
                : 'Saved',
        readers:
          result.draft || req.kind === 'duplicate'
            ? []
            : agents.filter((a) => result.changes.some((c) => c.readers.includes(a))),
        undo: req.kind === 'undo' ? 0 : undo,
      })
      if (compact) setTimeout(close, 900)
    } catch (e) {
      setError(String(e))
      await refresh()
    } finally {
      setBusy(false)
    }
  }
  /** Takes back what was just saved. The backend refuses when a file changed since. */
  async function takeBack(id: number) {
    if (busy || !w) return
    setBusy(true)
    setToast(undefined)
    try {
      const { token } = await invoke<Preview>('preview', {
        req: { kind: 'undo', id, profile: w.selected, scope, generation: w.generation },
      })
      await invoke('confirm', { token })
      await refresh()
      setToast({ text: 'Undone' })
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
      if (req.kind === 'forget' && req.paths![0] === scope) reset()
      else if (req.kind === 'archive' && req.profile === w?.selected) reset(scope)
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
        else if (file) go({ file: '' })
        else if (query) setView({ ...view, query: '' })
        else if (agent) go({ agent: null })
        else if (page !== 'overview') go({ page: 'overview' })
      }
      if (e.metaKey || e.ctrlKey) {
        if (e.shiftKey && e.code === 'Space') {
          e.preventDefault()
          void capture()
        }
        if ((e.key === 'k' || e.key === 'f') && !compact) {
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
        {error || 'Opening Tackroom…'}
        {error && <button onClick={() => reset()}>Open Personal</button>}
      </div>
    )
  const { files, routes, alerts, styles } = data.inventory
  const entries = Object.entries(files)
  const prefix = person?.name ?? 'Project files'
  const unsaved = (p: string) => {
    const key = JSON.stringify([scope, w.selected, p]),
      draft = localStorage.getItem(key)
    return draft !== null && draft !== (JSON.parse(localStorage.getItem(key + 'base') ?? 'null') ?? '')
  }
  const display = (p: string) => short(p, data, scope)
  // Profiles stay out of sight until there is something to choose between.
  const many = w.profiles.length > (scope ? 0 : 1)
  const live = scope ? 'the project' : w.active_name
  const q = query.toLowerCase().trim()
  const match = (v: Item) => q && (v.text ?? '').split('\n').find((line) => line.toLowerCase().includes(q))
  const onPage = entries.filter(([p, v]) =>
    !q
      ? page === 'overview' || page === v.kind
      : [p, v.name, v.description, v.text, v.warning, ...v.aliases, ...v.readers]
          .join(' ')
          .toLowerCase()
          .includes(q),
  )
  const shown = onPage
    .filter(([, v]) => !agent || v.readers.includes(agent))
    .sort(
      (a, b) =>
        Number(!!b[1].text) - Number(!!a[1].text) ||
        a[1].kind.localeCompare(b[1].kind) ||
        a[1].name.localeCompare(b[1].name),
    )
  const home = page === 'overview' && !agent && !q
  const chosen = file || focus
  const item = files[chosen]
  const skills = entries.filter(([, v]) => v.kind === 'skill')
  const add = (p: string) => setSelected(toggle(selected, p))
  const open = (p: string) => go({ file: p })
  const copy = (paths: string[], target: Agent, p = w.selected) =>
    preview({ kind: 'copy', source: w.selected, paths, agent: target, profile: p })
  const inUse = (p: string, v: Item) =>
    v.kind === 'style' &&
    [v.name, basename(p).replace(/\.md$/, '')].includes(data.inventory.active_style ?? '')
  const reveal = (path: string) => invoke('reveal', { path }).catch((e) => setError(String(e)))
  const clip = (value: string, done: string) =>
    navigator.clipboard
      .writeText(value)
      .then(() => setToast({ text: done }))
      .catch(() => setError('Select the text and press ⌘C.'))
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
    void copy(
      selected.includes(from.path) ? selected : [from.path],
      (target.dataset.agent as Agent | undefined) ?? files[from.path].readers[0],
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
      <button aria-label="Close message" onClick={() => setError('')}>
        <X />
      </button>
    </div>
  )
  const composer = (
    <Composer
      key={JSON.stringify([scope, w.selected, reload])}
      scope={scope}
      compact={compact}
      data={data}
      named={many}
      disabled={busy || !!w.recovery}
      review={(req) => preview(req, 'compose')}
    />
  )
  const copyMenu = (paths: string[], label: string, className: string) => (
    <Menu className={className} label={label}>
      {agents.map((a) => {
        const has = paths.every((p) => files[p]?.readers.includes(a))
        return (
          <button key={a} disabled={has && !many} onClick={() => copy(paths, a)}>
            <Worker agent={a} />
            {a}
            <i />
            {has && <small>Has it</small>}
          </button>
        )
      })}
    </Menu>
  )
  const undo = (id: number) => void preview({ kind: 'undo', id })
  const newest = new Set<string>()
  const changed = new Set(data.history.map((r) => r.path).filter((p, i, all) => all.indexOf(p) !== i))
  const versions = data.history
    .filter((r) => (file ? r.path === file : changed.has(r.path)))
    .map((r) => {
      const now = !newest.has(r.path)
      newest.add(r.path)
      return (
        <div className="row bar" key={r.id}>
          {!file && now && <span className="gap" />}
          {!file && !now && (
            <input
              type="checkbox"
              aria-label={'Pick ' + basename(r.path) + ' from ' + when(r.time)}
              checked={revs.some((x) => x.id === r.id)}
              onChange={() =>
                setRevs(
                  revs.some((x) => x.id === r.id)
                    ? revs.filter((x) => x.id !== r.id)
                    : [...revs.filter((x) => x.path !== r.path), r],
                )
              }
            />
          )}
          <button className="grow entry" disabled={now} onClick={() => restore([r])}>
            {!file && <b className="cut">{files[r.path]?.name ?? basename(r.path)}</b>}
            <span className={file ? '' : 'muted'}>
              {sources[r.source] ?? 'Saved here'}
              {r.deleted && ' · no file'}
              {many && r.profile && ' · ' + r.profile}
            </span>
            {!file && <small className="cut">{display(r.path)}</small>}
            <i />
            {now && <small className="tag">Current</small>}
            <time title={new Date(r.time * 1000).toLocaleString()}>{when(r.time)}</time>
            {now ? <span className="gap" /> : <ChevronRight />}
          </button>
        </div>
      )
    })
  const history = (
    <>
      <div className="bar">
        <h1>History</h1>
        <i />
        <button className="quiet" onClick={() => setForm({ kind: 'clear history' })}>
          Clear history…
        </button>
      </div>
      {w.groups.length ? (
        <Saves list={w.groups} undo={undo} busy={busy} />
      ) : (
        <p>Nothing saved here yet. Every change you make in Tackroom shows up here, with an Undo.</p>
      )}
      <details hidden={!versions.length}>
        <summary>Older versions of each file · {versions.length - changed.size}</summary>
        {!!revs.length && (
          <div className="bar">
            <button className="primary" onClick={() => restore(revs)}>
              Restore {plural(revs.length, 'file')}…
            </button>
          </div>
        )}
        <div className="rows">{versions}</div>
      </details>
    </>
  )
  const change = w.changes.find((c) => c.path === file || c.path + '/SKILL.md' === file)
  const editor = current && (
    <>
      <div className="bar">
        <button aria-label="Back to the list" onClick={() => go({ file: '' })}>
          <ArrowLeft />
        </button>
        <h1 className="cut">{current.name}</h1>
        <Readers list={current.readers} />
        {inUse(file, current) && <small className="tag">In use</small>}
        <i />
        <button title="Show in Finder" aria-label="Show in Finder" onClick={() => reveal(file)}>
          <FolderSearch />
        </button>
        <button title="Copy text" aria-label="Copy text" onClick={() => clip(text, 'Text copied')}>
          <Copy />
        </button>
        {current.kind === 'skill' && copyMenu([file], 'Copy to…', 'secondary')}
        {!current.locked && (
          <button className="primary" disabled={!dirty || busy} onClick={saveFile}>
            Review <kbd>⌘↩</kbd>
          </button>
        )}
      </div>
      <div className="bar tabs">
        {['Text', 'Changes', 'Versions'].map((t) => (
          <button key={t} aria-pressed={tab === t} onClick={() => setTab(t)}>
            {t}
          </button>
        ))}
        <i />
        {dirty ? (
          <button onClick={discard}>Drop my edits</button>
        ) : (
          <small className="cut" title={file}>
            {display(file)}
          </small>
        )}
      </div>
      {current.locked && (
        <p className="locked">
          <Lock /> <b>Read-only here.</b> {current.locked}
        </p>
      )}
      {dirty && base !== current.text && (
        <div className="note warn">
          This file changed in another app while you were editing. Compare both under Changes.{' '}
          <button
            className="secondary"
            onClick={() => {
              localStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
              redraw(updated + 1)
            }}
          >
            Keep my edits
          </button>
        </div>
      )}
      {current.warning && (
        <p className="note warn">
          <AlertCircle /> {current.warning}
        </p>
      )}
      <textarea
        hidden={tab !== 'Text'}
        spellCheck={false}
        aria-label="File text"
        className="source"
        value={text}
        readOnly={!!current.locked}
        placeholder="Write an instruction…"
        onChange={(e) => {
          if (typed === null) localStorage.setItem(draftKey + 'base', JSON.stringify(current.text))
          localStorage.setItem(draftKey, e.target.value)
          redraw(updated + 1)
        }}
      />
      {tab === 'Changes' &&
        (dirty ? (
          <Comparison edit={{ path: file, before: current.text, after: text }} />
        ) : change ? (
          <Difference change={change} display={display} />
        ) : (
          <p>No unsaved changes.</p>
        ))}
      {tab === 'Versions' &&
        (versions.length ? <div className="rows">{versions}</div> : <p>No other versions yet.</p>)}
    </>
  )
  const compare = (
    <>
      <div className="bar wrap">
        <h1>{prefix}</h1>
        <small>compared with {live}</small>
        <i />
        {!scope && (
          <button className="primary" onClick={() => preview({ kind: 'switch' })}>
            Switch to this…
          </button>
        )}
      </div>
      {w.changes.length ? (
        <div className="bar wrap">
          <button onClick={() => setSelected(selected.length ? [] : w.changes.map((c) => c.path))}>
            {selected.length ? 'Pick none' : 'Pick all'}
          </button>
          <i />
          <button
            className="secondary"
            disabled={!selected.length}
            onClick={() => preview({ kind: 'import', paths: selected })}
          >
            Take from {live}
          </button>
          <button
            className="secondary"
            disabled={!selected.length}
            onClick={() => preview({ kind: 'promote', paths: selected })}
          >
            Copy to {live}
          </button>
        </div>
      ) : (
        <p>No differences. Edit a file here and it shows up.</p>
      )}
      {w.changes.map((c) => (
        <div key={c.path}>
          <label>
            <input type="checkbox" checked={selected.includes(c.path)} onChange={() => add(c.path)} />
            {basename(c.path)}
          </label>
          <Difference change={c} display={display} />
        </div>
      ))}
    </>
  )

  const list = (
    <>
      <div className="bar wrap">
        <h1>{q ? 'Results' : page === 'overview' ? agent : labels[page]}</h1>
        <small>
          {plural(shown.length, page === 'skill' && !q ? 'skill' : page === 'style' && !q ? 'style' : 'file')}
        </small>
        <i />
        {page === 'style' && (
          <>
            <small>Switch with /output-style in Claude Code</small>
            <button className="secondary" onClick={() => setForm({ kind: 'style' })}>
              <Plus />
              New style
            </button>
          </>
        )}
        {selected.length > 0 && (
          <>
            <button className="quiet" onClick={() => setSelected([])}>
              Clear
            </button>
            {copyMenu(selected, 'Copy ' + selected.length + ' to…', 'primary')}
          </>
        )}
      </div>
      <div className="filters chips" hidden={page === 'style' && !q}>
        {agents.map((a) => (
          <button
            key={a}
            className={'chip c' + agents.indexOf(a)}
            aria-pressed={a === agent}
            data-agent={a}
            onClick={() =>
              q ? setView({ ...view, agent: a === agent ? null : a }) : go({ agent: a === agent ? null : a })
            }
          >
            <Worker agent={a} size={17} />
            {a}
            {a === agent ? (
              <Check />
            ) : (
              <small>{onPage.filter(([, v]) => v.readers.includes(a)).length}</small>
            )}
          </button>
        ))}
      </div>
      <div className="rows">
        {shown.map(([p, v], index) => {
          const Icon = icons[v.kind]
          const line = match(v)
          const hit = q && line ? line.toLowerCase().indexOf(q) : -1
          const from = Math.max(0, hit - 30)
          return (
            <div
              key={p}
              className={'row bar ' + (focus === p ? 'on ' : '') + (selected.includes(p) ? 'picked' : '')}
              data-skill={v.kind === 'skill' || undefined}
              onClick={() => setFocus(p)}
            >
              <Icon />
              {v.kind === 'skill' && (
                <input
                  aria-label={'Select ' + v.name}
                  type="checkbox"
                  checked={selected.includes(p)}
                  onChange={() => add(p)}
                />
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
                  const start = drag.current
                  if (
                    start &&
                    e.currentTarget.hasPointerCapture(e.pointerId) &&
                    !start.moving &&
                    Math.hypot(e.clientX - start.x, e.clientY - start.y) > 5
                  ) {
                    start.moving = true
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
                    const next = index + (e.key === 'ArrowDown' ? 1 : -1)
                    if (next < 0) search.current?.focus()
                    else document.querySelectorAll<HTMLButtonElement>('.entry')[next]?.focus()
                  }
                  if (e.key === ' ') {
                    e.preventDefault()
                    if (v.kind === 'skill') add(p)
                    else setFocus(p)
                  }
                }}
              >
                <b className="cut">{v.name}</b>
                {unsaved(p) && <small className="tag warm">Unsaved</small>}
                {inUse(p, v) && <small className="tag">In use</small>}
                {v.text === null && <small className="tag">Not created yet</small>}
                {hit >= 0 && line ? (
                  <small className="cut hit">
                    {from > 0 && '…'}
                    {line.slice(from, hit)}
                    <mark>{line.slice(hit, hit + q.length)}</mark>
                    {line.slice(hit + q.length)}
                  </small>
                ) : (
                  <small className="cut" title={p}>
                    {v.kind === 'instruction' || !v.description ? display(v.path) : v.description}
                  </small>
                )}
                <i />
                {v.warning && (
                  <span title={v.warning}>
                    <AlertCircle className="warn" />
                  </span>
                )}
                {v.locked && (
                  <span title={'Read-only here. ' + v.locked}>
                    <Lock />
                  </span>
                )}
                <Readers list={v.readers} slots />
                <time>{v.modified ? when(v.modified) : ''}</time>
              </button>
            </div>
          )
        })}
        {!shown.length && (
          <p>
            {q
              ? 'Nothing found for “' + query.trim() + '”.'
              : page === 'skill'
                ? 'No skills here yet. A skill is a folder with a SKILL.md file.'
                : page === 'style'
                  ? 'No output styles yet. They change how Claude Code answers.'
                  : 'Nothing here.'}
          </p>
        )}
      </div>
    </>
  )
  const inspector = (
    <aside className="inspector">
      <div className="bar">
        <h2>Details</h2>
        <i />
        <button aria-label="Close details" onClick={() => setRight(false)}>
          <X />
        </button>
      </div>
      {item ? (
        <>
          <div>
            <b>{item.name}</b>
            {item.description && <p>{item.description}</p>}
          </div>
          <div>
            <h3>Location</h3>
            <code title={chosen}>{display(chosen)}</code>
            <div className="bar wrap">
              <button className="secondary" onClick={() => reveal(chosen)}>
                Show in Finder
              </button>
              <button className="secondary" onClick={() => clip(chosen, 'Path copied')}>
                Copy path
              </button>
            </div>
          </div>
          <div>
            <h3>Read by</h3>
            {item.readers.map((a) => {
              const via = [item.path, ...item.aliases].filter((p) => p !== chosen && routes[p]?.includes(a))
              const through = a === 'Claude Code' && !routes[chosen]?.includes(a) ? item.imported_by : []
              return (
                <button
                  key={a}
                  className="line"
                  onClick={() => go({ file: '', page: 'overview', agent: a, query: '' })}
                >
                  <Worker agent={a} size={18} />
                  <span>{a}</span>
                  <small className="cut" title={[...via, ...through].join('\n')}>
                    {[...via, ...through].map((p) => 'through ' + display(p)).join(', ')}
                  </small>
                </button>
              )
            })}
            {!item.readers.length && <p>No tool reads this file.</p>}
          </div>
          {item.locked && (
            <div>
              <h3>Read-only here</h3>
              <p>{item.locked}</p>
            </div>
          )}
          {item.warning && (
            <div>
              <h3>Needs a look</h3>
              <p className="warn">{item.warning}</p>
            </div>
          )}
          {!file && (
            <button className="secondary" onClick={() => open(chosen)}>
              Open <ArrowRight />
            </button>
          )}
        </>
      ) : (
        <p>Pick a file to see where it is and which tools read it.</p>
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
          <small className={p.id === w.active ? 'live' : ''}>
            {p.id === w.active ? 'In use' : scope ? 'Saved' : 'Draft'}
          </small>
        </button>
        <button
          aria-label={'Rename or archive ' + p.name}
          onClick={() => setForm({ kind: 'rename', name: p.name, profile: p.id })}
        >
          <Ellipsis />
        </button>
      </div>
    ))
  const navigation = (
    <>
      <button title="Show or hide the sidebar" onClick={() => setLeft(!left)}>
        <PanelLeft />
      </button>
      {left && <strong data-tauri-drag-region>Tackroom</strong>}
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
          aria-label="Search"
          value={query}
          ref={search}
          onKeyDown={(e) => {
            if (!q) return
            if (e.key === 'Enter' && shown.length) {
              e.preventDefault()
              open(shown[0][0])
            }
            if (e.key === 'ArrowDown') {
              e.preventDefault()
              document.querySelector<HTMLButtonElement>('.rows .entry')?.focus()
            }
          }}
          onChange={(e) => {
            const next: View = { ...view, file: '', page: 'overview', agent: null, query: e.target.value }
            if (query) setView(next)
            else go(next)
          }}
        />
        {query ? (
          <button aria-label="Clear search" onClick={() => setView({ ...view, query: '' })}>
            <X />
          </button>
        ) : (
          <kbd>⌘K</kbd>
        )}
      </div>
      <nav>
        {(Object.keys(nav) as (keyof typeof nav)[]).map((k) => {
          const Icon = nav[k]
          return (
            <button
              key={k}
              aria-pressed={page === k && !query && !(k === 'overview' && !!agent)}
              onClick={() => go({ page: k, query: '', agent: null, file: '' })}
            >
              <Icon />
              {labels[k]}
              <i />
              {k in kinds && <small>{entries.filter(([, v]) => v.kind === k).length}</small>}
            </button>
          )
        })}
      </nav>
      <div className="bar sectiontitle">Places</div>
      <button aria-current={!scope ? 'location' : undefined} onClick={() => reset()}>
        <UserRound />
        Personal
      </button>
      {data.recent.map((p) => (
        <div className="bar navrow" key={p}>
          <button
            className="grow"
            title={p}
            aria-current={p === scope ? 'location' : undefined}
            onClick={() => reset(p)}
          >
            <FolderOpen />
            <span className="cut">{basename(p)}</span>
          </button>
          <button
            className="remove"
            title="Remove from this list. Its files stay."
            aria-label={'Remove ' + basename(p) + ' from the list'}
            onClick={() => manage({ kind: 'forget', paths: [p] })}
          >
            <X />
          </button>
        </div>
      ))}
      <button className="quiet" onClick={project}>
        <Plus />
        Open project…
      </button>
      {many && (
        <>
          <div className="bar sectiontitle">
            {scope ? 'Snapshots' : 'Profiles'}
            <i />
            <button
              title={scope ? 'Save a snapshot…' : 'New profile…'}
              aria-label={scope ? 'Save a snapshot' : 'New profile'}
              onClick={duplicate}
            >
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
              Differences
              <i />
              <small>{w.changes.length}</small>
            </button>
          )}
          {w.profiles.some((p) => p.archived) && (
            <details>
              <summary>Archived</summary>
              {w.profiles
                .filter((p) => p.archived)
                .map((p) => (
                  <button key={p.id} onClick={() => manage({ kind: 'restore profile', profile: p.id })}>
                    Bring back {p.name}
                  </button>
                ))}
            </details>
          )}
        </>
      )}
      <i />
      {!many && (
        <button className="quiet" onClick={duplicate}>
          <GitCompareArrows />
          {scope ? 'Save a snapshot…' : 'New profile…'}
        </button>
      )}
      <button className="quiet" onClick={capture}>
        <SquarePen />
        Quick rule
        <i />
        <kbd>{data.shortcut ? '⇧⌘Space' : '⌘N'}</kbd>
      </button>
    </aside>
  )
  const result = review?.result
  const again = (part: Partial<Request>) => preview({ ...review!.req, ...part }, review!.key)
  const modal =
    review && result ? (
      <Modal
        busy={busy}
        title={
          review.req.kind === 'duplicate'
            ? 'What will be saved'
            : review.req.kind === 'switch'
              ? 'Switch to ' + prefix
              : review.req.kind === 'copy'
                ? 'Copy to ' + review.req.agent
                : review.req.kind === 'undo'
                  ? 'Undo this change'
                  : 'Review changes'
        }
        close={() => {
          setReview(undefined)
          setError('')
        }}
      >
        <div className="flow">
          <p>
            {review.req.kind === 'duplicate'
              ? plural(result.changes.length, 'file') +
                ' · ' +
                size(result.changes.reduce((n, c) => n + c.bytes, 0)) +
                '. Kept in Tackroom as ' +
                review.req.name +
                '. Your own files stay as they are.'
              : result.draft
                ? 'Only changes ' +
                  w.profiles.find((p) => p.id === result.draft)?.name +
                  '. Your tools see it after you switch to it.'
                : 'Changes ' +
                  plural(result.changes.length, review.req.kind === 'copy' ? 'folder' : 'file') +
                  '. You can undo it. New sessions pick it up.'}
          </p>
          {w.generation !== review.generation && (
            <p className="note warn">Something else was saved in the meantime. Go back and review again.</p>
          )}
          {result.blocks.map((n) => (
            <p key={n} className="note warn">
              <AlertCircle /> {n}
            </p>
          ))}
          {result.notes.map((n, i) => (
            <p key={i} className={n.startsWith('Check') ? 'warn' : ''}>
              {n.replaceAll(data.home, '~')}
            </p>
          ))}
          {review.req.kind === 'copy' && (
            <details className="options" open={result.blocks.length > 0 || undefined}>
              <summary>Options</summary>
              {review.req.paths!.length === 1 && (
                <label>
                  New name
                  <input
                    type="text"
                    value={name}
                    placeholder={files[review.req.paths![0]]?.name}
                    onChange={(e) => setName(e.target.value)}
                  />
                  {name !== (review.req.name ?? '') && (
                    <button className="secondary" onClick={() => again({ name })}>
                      Use name
                    </button>
                  )}
                </label>
              )}
              <label>
                <input
                  type="checkbox"
                  checked={!!review.req.replace}
                  onChange={(e) => again({ replace: e.target.checked })}
                />
                Replace a skill that is already there
              </label>
              {!w.draft && review.req.agent === 'Codex' && !result.draft && (
                <label>
                  <input
                    type="checkbox"
                    checked={!!review.req.link}
                    onChange={(e) => again({ link: e.target.checked })}
                  />
                  Share one copy by link, so an edit reaches both
                </label>
              )}
              {many && (
                <label>
                  Save in
                  <select
                    value={review.req.profile}
                    onChange={(e) => again({ profile: Number(e.target.value), link: false })}
                  >
                    {scope && <option value={0}>Project files</option>}
                    {w.profiles
                      .filter((p) => !p.archived)
                      .map((p) => (
                        <option value={p.id} key={p.id}>
                          {p.name}
                          {p.id === w.active ? ' · in use' : ' · draft'}
                        </option>
                      ))}
                  </select>
                </label>
              )}
            </details>
          )}
          {result.changes.map((c) =>
            review.req.kind === 'duplicate' ? (
              <code key={c.path}>
                {display(c.path)} · {c.bytes ? size(c.bytes) : 'no file yet'}
              </code>
            ) : (
              <Difference key={c.path} change={c} display={display} />
            ),
          )}
          {review.req.kind !== 'copy' && result.changes.some((c) => c.conflict) && (
            <label>
              <input
                type="checkbox"
                checked={!!review.req.replace}
                onChange={(e) => again({ replace: e.target.checked })}
              />
              Use the new version for the files that changed in both places
            </label>
          )}
          {!result.changes.length && result.blocked && !result.notes.length && !result.blocks.length && (
            <p>Nothing to change.</p>
          )}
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
            disabled={
              busy ||
              result.blocked ||
              w.generation !== review.generation ||
              (review.req.kind === 'copy' && name !== (review.req.name ?? ''))
            }
            onClick={confirm}
          >
            {busy
              ? 'Saving…'
              : review.req.kind === 'duplicate'
                ? 'Save ' + review.req.name
                : review.req.kind === 'switch'
                  ? 'Switch'
                  : review.req.kind === 'undo'
                    ? 'Undo'
                    : result.draft
                      ? 'Save draft'
                      : 'Apply changes'}{' '}
            <kbd>⌘↩</kbd>
          </button>
        </footer>
      </Modal>
    ) : form ? (
      <Modal
        title={
          (
            {
              duplicate: scope ? 'Save a snapshot' : 'New profile',
              rename: 'Rename or archive',
              style: 'New output style',
              'clear history': 'Clear history?',
            } as Record<string, string>
          )[form.kind]
        }
        close={() => {
          setForm(undefined)
          setError('')
        }}
      >
        <div className="flow">
          {form.kind === 'clear history' ? (
            <p>
              Deletes every saved version and every Undo, for Personal and all projects, and frees{' '}
              {size(w.storage)}. Your files stay as they are. You can't take this back.
            </p>
          ) : (
            <input
              type="text"
              aria-label="Name"
              placeholder={form.kind === 'style' ? 'Style name' : 'Name'}
              value={form.name ?? ''}
              onChange={(e) => setForm({ ...form, name: e.target.value })}
            />
          )}
          {form.kind === 'style' && (
            <>
              <textarea
                value={style}
                aria-label="Style text"
                onChange={(e) => setStyle(e.target.value)}
                placeholder="How should Claude answer?"
              />
              <label>
                <input type="checkbox" checked={keep} onChange={(e) => setKeep(e.target.checked)} /> Keep
                Claude's own coding instructions
              </label>
            </>
          )}
          {form.kind === 'duplicate' && (
            <>
              <p>
                {scope
                  ? 'Saves how the project files are now, so you can compare or go back later.'
                  : 'A second set of rules to try things in. Your tools keep using ' +
                    w.active_name +
                    ' until you switch.'}{' '}
                Instructions, rules and output styles are always in it. Pick the skills to add.
              </p>
              {skills.map(([p, v]) => {
                const shared = v.path !== p || v.aliases.length > 0
                return (
                  <label key={p} title={p}>
                    <input
                      type="checkbox"
                      disabled={shared}
                      checked={form.paths?.includes(p)}
                      onChange={() => setForm({ ...form, paths: toggle(form.paths!, p) })}
                    />
                    {v.name} <small>{shared ? 'Shared by link, so it stays out' : display(p)}</small>
                  </label>
                )
              })}
            </>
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
            disabled={busy || (form.kind !== 'clear history' && !form.name?.trim())}
            onClick={() => {
              if (form.kind === 'rename' || form.kind === 'clear history') void manage(form)
              else if (form.kind === 'style') {
                const title = form.name!.trim(),
                  slug = title
                    .toLowerCase()
                    .replace(/[^a-z0-9]+/g, '-')
                    .replace(/^-|-$/g, '')
                if (!slug || !style.trim()) {
                  setError('Enter a style name and its text.')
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
                        JSON.stringify(title) +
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
            {form.kind === 'rename' ? 'Rename' : form.kind === 'clear history' ? 'Clear history' : 'Review'}
          </button>
        </footer>
      </Modal>
    ) : null
  const recovery = w.recovery && (
    <div className="error">
      <b>A save was cut off half way. Saving is paused until you choose.</b>
      <pre>{w.recovery.replaceAll(data.home, '~')}</pre>
      <div className="bar wrap">
        <button className="secondary" onClick={() => manage({ kind: 'retry' })}>
          Put everything back
        </button>
        <button className="secondary" onClick={() => manage({ kind: 'keep external' })}>
          Put back all but the files another app changed
        </button>
      </div>
    </div>
  )
  const note = toast && (
    <div className="toast" role="status">
      {toast.readers?.length ? toast.readers.map((a) => <Worker key={a} agent={a} size={18} />) : <Check />}
      <span>{toast.text}</span>
      {!!toast.undo && !compact && (
        <button className="secondary" disabled={busy} onClick={() => takeBack(toast.undo!)}>
          Undo
        </button>
      )}
    </div>
  )
  if (compact)
    return (
      <div className="capture">
        <div className="bar" data-tauri-drag-region>
          <h2 data-tauri-drag-region>Quick rule</h2>
          <i data-tauri-drag-region />
          <select aria-label="Place" value={scope} onChange={(e) => reset(e.target.value)}>
            <option value="">Personal</option>
            {data.recent.map((p) => (
              <option key={p} value={p}>
                {basename(p)}
              </option>
            ))}
          </select>
          <button title="Open project…" aria-label="Open project" onClick={project}>
            <FolderOpen />
          </button>
          {many && (
            <select
              aria-label="Profile"
              value={w.selected}
              onChange={(e) => reset(scope, Number(e.target.value))}
            >
              {scope && <option value={0}>Project files</option>}
              {w.profiles
                .filter((p) => !p.archived)
                .map((p) => (
                  <option key={p.id} value={p.id}>
                    {p.name}
                  </option>
                ))}
            </select>
          )}
        </div>
        {!modal && err}
        {recovery}
        {composer}
        {modal}
        {note}
      </div>
    )
  return (
    <div className={'shell' + (dragging ? ' dragging' : '') + (busy ? ' busy' : '')}>
      {left && sidebar}
      <main>
        <header data-tauri-drag-region className={'bar ' + (!left ? 'inset' : '')}>
          {!left && navigation}
          <span className="cut">{basename(scope) || 'Personal'}</span>
          {many && (
            <>
              <span className="slash">/</span>
              <span className="cut">{prefix}</span>
            </>
          )}
          {(file || !home) && (
            <>
              <span className="slash">/</span>
              <b className="cut">
                {file
                  ? (current?.name ?? basename(file))
                  : q
                    ? 'Search'
                    : page === 'overview'
                      ? agent
                      : labels[page]}
              </b>
            </>
          )}
          <i data-tauri-drag-region />
          {w.draft && !scope && <small className="cut">Your tools use {w.active_name}</small>}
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
            title="Look again"
            aria-label="Look again"
            onClick={() => {
              setError('')
              void refresh()
            }}
          >
            <RefreshCw />
          </button>
          <button title="Details" aria-label="Details" aria-pressed={right} onClick={() => setRight(!right)}>
            <PanelRight />
          </button>
        </header>
        {!modal && err}
        {recovery}
        <div className="work">
          <div className="center">
            <article ref={scroll}>
              {file ? (
                editor || <p>This file is gone.</p>
              ) : page === 'history' ? (
                history
              ) : page === 'compare' ? (
                compare
              ) : home ? (
                <Home
                  data={data}
                  scope={scope}
                  open={open}
                  personal={(p) => go({ ...first, file: p })}
                  list={(a, only) => go({ agent: a, page: only ? 'skill' : 'overview' })}
                  write={(a) => {
                    localStorage.setItem('targets', JSON.stringify([a]))
                    setReload(reload + 1)
                    setTimeout(
                      () => document.querySelector<HTMLTextAreaElement>('.composer textarea')?.focus(),
                      30,
                    )
                  }}
                  undo={undo}
                  history={() => go({ page: 'history' })}
                  busy={busy}
                />
              ) : (
                list
              )}
            </article>
            {!file && page !== 'history' && page !== 'compare' && composer}
          </div>
          {right && inspector}
        </div>
      </main>
      {modal}
      {note}
    </div>
  )
}
createRoot(document.getElementById('root')!).render(<App />)
